//! Updates, as the desktop app does them: this repository's GitHub releases are
//! checked in the background, the newer app is downloaded and staged next to
//! the running one, and the title bar offers "Restart to update".
//!
//! Network and file work runs on a thread of its own through the tools every
//! Mac has (`curl`, `ditto`, `plutil`; `tar` on Linux), so the interface never
//! waits on it and no HTTP stack is linked. Only an installed app updates: a
//! development build says so instead, because there is nothing to swap.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use nsh_core::prelude::*;
use serde_json::Value;

/// The repository releases come from, for the About links. `PI_GPUI_REPOSITORY`
/// overrides it, so a fork checks its own releases instead of installing the
/// upstream's builds over itself.
pub const DEFAULT_REPOSITORY: &str = "sternelee/pi-gpui";

pub fn repository() -> String {
    std::env::var("PI_GPUI_REPOSITORY")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_REPOSITORY.to_owned())
}

pub fn repository_url() -> String {
    format!("https://github.com/{}", repository())
}

/// A semantic version, as releases and this app both carry it. Field order
/// makes the derived ordering compare major, then minor, then patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    /// Finds the first `x.y.z` in `text`, ignoring prefixes such as `v`.
    pub fn find_in(text: &str) -> Option<Self> {
        text.split(|character: char| !(character.is_ascii_digit() || character == '.'))
            .find_map(|candidate| {
                let mut parts = candidate.split('.');
                let major = parts.next()?.parse().ok()?;
                let minor = parts.next()?.parse().ok()?;
                let patch = parts.next()?.parse().ok()?;
                Some(Self {
                    major,
                    minor,
                    patch,
                })
            })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Where the update stands. `Ready` means it is staged next to the app and a
/// restart swaps the two.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    Downloading(Version),
    Ready(Version),
    Failed(String),
}

impl Status {
    /// The status as the app reads it: a state, the version it is about, and
    /// what went wrong. `revision` lets the app poll without redrawing for
    /// nothing.
    fn json(&self) -> Value {
        match self {
            Status::Idle => serde_json::json!({ "state": "idle" }),
            Status::Checking => serde_json::json!({ "state": "checking" }),
            Status::Downloading(version) => {
                serde_json::json!({ "state": "downloading", "version": version.to_string() })
            }
            Status::Ready(version) => {
                serde_json::json!({ "state": "ready", "version": version.to_string() })
            }
            Status::Failed(message) => {
                serde_json::json!({ "state": "failed", "message": message })
            }
        }
    }
}

struct Inner {
    status: Status,
    current: Version,
    /// The running `.app`, `None` for a development build.
    bundle: Option<PathBuf>,
    /// The result of a check the user asked for, shown once.
    manual: Option<Status>,
    manual_wanted: bool,
    /// The version before this launch, when the app was just updated.
    updated_from: Option<String>,
    /// Bumped whenever `status` changes.
    revision: u64,
}

/// The updater, as TSX drives it: ask for a check, read the status, restart
/// when the update is ready. Nothing here blocks the interface.
#[class]
pub struct Updater {
    inner: Arc<Mutex<Inner>>,
}

#[class]
impl Updater {
    /// `version` is this build's: the app passes the one it shows in About.
    pub fn new(version: String) -> Self {
        let current = pretend_version()
            .or_else(|| Version::find_in(&version))
            .unwrap_or(Version {
                major: 0,
                minor: 0,
                patch: 0,
            });
        Updater {
            inner: Arc::new(Mutex::new(Inner {
                status: Status::Idle,
                current,
                bundle: running_bundle(),
                manual: None,
                manual_wanted: false,
                updated_from: remember_version(&version),
                revision: 0,
            })),
        }
    }

    /// Where the update stands: `state`, `version`, `message`, `current` and
    /// `revision`, as JSON.
    pub fn status(&self) -> String {
        let inner = self.inner.lock().unwrap();
        let mut status = inner.status.json();
        status["current"] = Value::String(inner.current.to_string());
        status["revision"] = Value::from(inner.revision);
        status["installed"] = Value::Bool(inner.bundle.is_some());
        status.to_string()
    }

    /// The result of a "Check for updates" the user asked for, once: JSON, or
    /// "" when there is nothing to say.
    pub fn take_manual_result(&self) -> String {
        let mut inner = self.inner.lock().unwrap();
        match inner.manual.take() {
            Some(status) => status.json().to_string(),
            None => String::new(),
        }
    }

    /// The version this build replaced, once.
    pub fn take_updated_from(&self) -> String {
        self.inner
            .lock()
            .unwrap()
            .updated_from
            .take()
            .unwrap_or_default()
    }

    /// Looks for a newer release. `manual` says the user asked, so the result is
    /// kept for the interface to show; a background check stays quiet unless it
    /// staged something.
    pub fn check(&self, manual: bool) {
        let mut inner = self.inner.lock().unwrap();
        if matches!(inner.status, Status::Checking | Status::Downloading(_)) {
            inner.manual_wanted |= manual;
            return;
        }
        if let Status::Ready(_) = inner.status {
            if manual {
                let status = inner.status.clone();
                inner.manual = Some(status);
                inner.revision += 1;
            }
            return;
        }
        let Some(bundle) = inner.bundle.clone() else {
            if manual {
                inner.manual = Some(Status::Failed(
                    "updates work in the installed app, not in a development build".to_owned(),
                ));
                inner.revision += 1;
            }
            return;
        };
        inner.manual_wanted = manual;
        inner.status = Status::Checking;
        inner.revision += 1;
        let current = inner.current;
        let state = Arc::clone(&self.inner);
        std::thread::spawn(move || {
            let release = match latest_release(current) {
                Ok(Some(release)) => release,
                Ok(None) => return finish(&state, Status::Idle),
                Err(error) => return finish(&state, Status::Failed(error)),
            };
            set_status(&state, Status::Downloading(release.version));
            let staged = stage(&release, &bundle);
            finish(
                &state,
                match staged {
                    Ok(()) => Status::Ready(release.version),
                    Err(error) => Status::Failed(error),
                },
            );
        });
    }

    /// Swaps the staged app in and starts it again. A development build runs
    /// itself again. Returns what went wrong, for the interface to show.
    pub fn restart(&self, update: bool) -> String {
        let inner = self.inner.lock().unwrap();
        let bundle = inner.bundle.clone();
        let ready = matches!(inner.status, Status::Ready(_));
        drop(inner);
        if update && bundle.is_some() && ready {
            self.restart_to_update()
        } else {
            match relaunch(None) {
                Ok(()) => String::new(),
                Err(error) => {
                    self.fail(error.clone());
                    error
                }
            }
        }
    }

    /// The repository the app updates from.
    pub fn repository(&self) -> String {
        repository()
    }

    /// Its page, for the About links.
    pub fn repository_url(&self) -> String {
        repository_url()
    }
}

impl Updater {
    /// Swaps the staged app in, relaunches it once this process has exited, and
    /// quits. The running process keeps working from the old files until it
    /// exits, as macOS allows.
    fn restart_to_update(&self) -> String {
        let Some(bundle) = self.inner.lock().unwrap().bundle.clone() else {
            return "there is no app to update".to_owned();
        };
        match swap_in_staged(&bundle) {
            Ok(old) => match relaunch(Some(&old)) {
                Ok(()) => String::new(),
                Err(error) => {
                    let _ = std::fs::rename(&bundle, &old);
                    self.fail(error.clone());
                    error
                }
            },
            Err(error) => {
                self.fail(error.clone());
                error
            }
        }
    }

    fn fail(&self, message: String) {
        let mut inner = self.inner.lock().unwrap();
        inner.status = Status::Idle;
        inner.manual = Some(Status::Failed(message));
        inner.revision += 1;
    }
}

fn set_status(state: &Arc<Mutex<Inner>>, status: Status) {
    let mut inner = state.lock().unwrap();
    inner.status = status;
    inner.revision += 1;
}

/// Ends a check: waiting plugins learn the result and the interface shows it,
/// and a failure or an unchanged version goes back to idle so the next check
/// starts clean.
fn finish(state: &Arc<Mutex<Inner>>, status: Status) {
    let mut inner = state.lock().unwrap();
    if std::mem::take(&mut inner.manual_wanted) {
        inner.manual = Some(status.clone());
    }
    if let Status::Failed(error) = &status {
        eprintln!("pi-gpui: update check failed: {error}");
    }
    inner.status = match status {
        Status::Failed(_) => Status::Idle,
        Status::Idle => Status::Idle,
        status => status,
    };
    inner.revision += 1;
}

struct Release {
    version: Version,
    url: String,
}

/// The newest release that is newer than `current`.
fn latest_release(current: Version) -> Result<Option<Release>, String> {
    let url = format!(
        "https://api.github.com/repos/{}/releases?per_page=30",
        repository()
    );
    let releases: Value = serde_json::from_slice(&fetch(&url, current)?)
        .map_err(|error| format!("unexpected answer from GitHub: {error}"))?;
    Ok(newer_releases(&releases, current, &asset_suffix(std::env::consts::ARCH))
        .into_iter()
        .next())
}

fn fetch(url: &str, current: Version) -> Result<Vec<u8>, String> {
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "30"])
        .args(["-H", "Accept: application/vnd.github+json"])
        .args(["-H", &format!("User-Agent: pi-gpui/{current}")])
        .arg(url)
        .output()
        .map_err(|error| format!("could not run curl: {error}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "GitHub did not answer: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// The end of this platform's release asset name: `Pi-GPUI-1.2.3-aarch64.zip`
/// on macOS, `pi-gpui-1.2.3-linux-x86_64.tar.gz` on Linux.
fn asset_suffix(arch: &str) -> String {
    if let Ok(suffix) = std::env::var("PI_GPUI_ASSET_SUFFIX") {
        return suffix;
    }
    if cfg!(target_os = "macos") {
        format!("-{arch}.zip")
    } else {
        format!("-linux-{arch}.tar.gz")
    }
}

/// Published releases newer than `current` with an asset ending in `suffix`,
/// newest first.
fn newer_releases(releases: &Value, current: Version, suffix: &str) -> Vec<Release> {
    let mut found: Vec<Release> = releases
        .as_array()
        .into_iter()
        .flatten()
        .filter(|release| {
            release["draft"].as_bool() != Some(true)
                && release["prerelease"].as_bool() != Some(true)
        })
        .filter_map(|release| {
            let version = Version::find_in(release["tag_name"].as_str()?)?;
            if version <= current {
                return None;
            }
            let assets = release["assets"].as_array()?;
            let url = assets
                .iter()
                .find(|asset| {
                    asset["name"]
                        .as_str()
                        .is_some_and(|name| name.ends_with(suffix))
                })
                .and_then(|asset| asset["browser_download_url"].as_str())
                .map(str::to_owned)?;
            Some(Release { version, url })
        })
        .collect();
    found.sort_by_key(|release| Reverse(release.version));
    found
}

/// Downloads and unpacks the release, checks it, and copies it next to the
/// running app (same volume, so the restart is two renames).
fn stage(release: &Release, bundle: &Path) -> Result<(), String> {
    let cache = pi_core::sessions::app_cache_directory()
        .ok_or("no home directory")?
        .join("updates")
        .join(release.version.to_string());
    let _ = std::fs::remove_dir_all(&cache);
    std::fs::create_dir_all(&cache).map_err(|error| error.to_string())?;
    let archive = cache.join("update.archive");
    run(Command::new("curl")
        .args(["-fsSL", "--max-time", "900", "-o"])
        .arg(&archive)
        .arg(&release.url))?;
    let unpacked = cache.join("unpacked");
    if !cfg!(target_os = "macos") {
        return stage_linux(release, bundle, &archive, &unpacked, &cache);
    }
    run(Command::new("ditto")
        .arg("-x")
        .arg("-k")
        .arg(&archive)
        .arg(&unpacked))?;
    let app = std::fs::read_dir(&unpacked)
        .map_err(|error| error.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))
        .ok_or("the download has no app inside")?;

    // The version inside has to be the one the release promised, so a broken
    // or replaced download never lands where the app was.
    let reported = plist_value(&app.join("Contents/Info.plist"), "CFBundleShortVersionString")?;
    if Version::find_in(&reported) != Some(release.version) {
        return Err(format!(
            "the download is not Pi GPUI {} ({reported})",
            release.version
        ));
    }

    let staged = staged_path(bundle)?;
    let _ = std::fs::remove_dir_all(&staged);
    run(Command::new("ditto").arg(&app).arg(&staged)).map_err(|error| {
        format!(
            "could not write next to the app in {} ({error}); move the app to a folder you can write to",
            bundle
                .parent()
                .map_or_else(String::new, |parent| parent.display().to_string())
        )
    })?;
    let _ = std::fs::remove_dir_all(&cache);
    Ok(())
}

/// Linux: the tarball holds `pi-gpui.app/` (`bin/`, `share/`). The new binary
/// must report the expected version before it is staged.
fn stage_linux(
    release: &Release,
    bundle: &Path,
    archive: &Path,
    unpacked: &Path,
    cache: &Path,
) -> Result<(), String> {
    std::fs::create_dir_all(unpacked).map_err(|error| error.to_string())?;
    run(Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(unpacked))?;
    let app = unpacked.join("pi-gpui.app");
    let binary = app.join("bin/pi-gpui");
    let output = Command::new(&binary)
        .arg("--version")
        .output()
        .map_err(|error| format!("the download has no working app: {error}"))?;
    let reported = String::from_utf8_lossy(&output.stdout);
    if Version::find_in(&reported) != Some(release.version) {
        return Err(format!(
            "the download is not Pi GPUI {} ({})",
            release.version,
            reported.trim()
        ));
    }
    let staged = staged_path(bundle)?;
    let _ = std::fs::remove_dir_all(&staged);
    run(Command::new("cp").arg("-a").arg(&app).arg(&staged)).map_err(|error| {
        format!(
            "could not write next to the app in {} ({error})",
            bundle
                .parent()
                .map_or_else(String::new, |parent| parent.display().to_string())
        )
    })?;
    let _ = std::fs::remove_dir_all(cache);
    Ok(())
}

/// Moves the running app aside and the staged one into its place. Returns
/// where the old app went (removed after the relaunch).
fn swap_in_staged(bundle: &Path) -> Result<PathBuf, String> {
    let staged = staged_path(bundle)?;
    if !staged.is_dir() {
        return Err("the downloaded update is gone; it will be downloaded again".to_owned());
    }
    let old = bundle.with_file_name(format!(
        ".{}.old",
        bundle
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("app")
    ));
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(bundle, &old).map_err(|error| format!("could not replace the app: {error}"))?;
    if let Err(error) = std::fs::rename(&staged, bundle) {
        let _ = std::fs::rename(&old, bundle);
        return Err(format!("could not install the update: {error}"));
    }
    Ok(old)
}

fn staged_path(bundle: &Path) -> Result<PathBuf, String> {
    let name = bundle
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("the app has no name")?;
    Ok(bundle.with_file_name(format!(".{name}.update")))
}

fn plist_value(plist: &Path, key: &str) -> Result<String, String> {
    let output = Command::new("plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(plist)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!("the download has no {key}"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn run(command: &mut Command) -> Result<(), String> {
    let output = command.output().map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

/// `…/Pi GPUI.app` when running from a bundle; on Linux the install folder from
/// the release tarball (`…/pi-gpui.app/bin/pi-gpui`). A binary a distro package
/// put in `/usr/bin` is not one: its package manager updates it.
fn running_bundle() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
    if !cfg!(target_os = "macos") {
        let bin = executable.parent()?;
        let prefix = bin.parent()?;
        return (bin.file_name()? == "bin" && prefix.extension()? == "app")
            .then(|| prefix.to_path_buf());
    }
    let contents = executable.parent()?.parent()?;
    let bundle = contents.parent()?;
    (contents.file_name()? == "Contents" && bundle.extension()? == "app")
        .then(|| bundle.to_path_buf())
}

/// A shell waits for this process to exit, removes the app it replaced, then
/// launches the app again; this process quits.
fn relaunch(old: Option<&Path>) -> Result<(), String> {
    let bundle = running_bundle();
    let cleanup = match old {
        Some(old) => format!("rm -rf {}; ", shell_quote(old)),
        None => String::new(),
    };
    let launch = match &bundle {
        Some(bundle) if cfg!(target_os = "macos") => format!("open {}", shell_quote(bundle)),
        Some(bundle) => format!("exec {}", shell_quote(&bundle.join("bin/pi-gpui"))),
        None => match std::env::current_exe() {
            Ok(executable) => format!("exec {}", shell_quote(&executable)),
            Err(error) => return Err(format!("could not find the app to relaunch: {error}")),
        },
    };
    let script = format!(
        "while kill -0 {pid} 2>/dev/null; do sleep 0.1; done; {cleanup}{launch}",
        pid = std::process::id(),
    );
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("could not relaunch: {error}; open the app again"))?;
    std::process::exit(0);
}

/// Testing aid: `PI_GPUI_PRETEND_VERSION=1.4.0` makes the app believe it is
/// that version, so the update flow can be tried against a real release.
fn pretend_version() -> Option<Version> {
    Version::find_in(&std::env::var("PI_GPUI_PRETEND_VERSION").ok()?)
}

/// Stores this launch's version; returns the previous one if it differs, so
/// the app can say it was just updated.
fn remember_version(current: &str) -> Option<String> {
    let version = Version::find_in(current)?;
    let path = pi_core::sessions::app_data_directory()?.join("last-version");
    let previous = std::fs::read_to_string(&path).ok();
    if previous.as_deref().map(str::trim) != Some(current) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, version.to_string());
    }
    previous
        .map(|previous| previous.trim().to_owned())
        .filter(|previous| previous != current)
}

fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn version(text: &str) -> Version {
        Version::find_in(text).unwrap()
    }

    fn releases() -> Value {
        let release = |tag: &str, prerelease: bool| {
            json!({
                "tag_name": tag,
                "draft": false,
                "prerelease": prerelease,
                "assets": [
                    {
                        "name": format!("Pi-GPUI-{}-aarch64.zip", &tag[1..]),
                        "browser_download_url": format!("https://example.com/{tag}.zip"),
                    },
                    {
                        "name": "pi-compat.json",
                        "browser_download_url": format!("https://example.com/{tag}.json"),
                    },
                ],
            })
        };
        json!([
            release("v0.3.0", true),
            release("v0.2.1", false),
            release("v0.1.0", false),
            release("v0.2.0", false),
        ])
    }

    #[test]
    fn a_version_is_the_first_number_in_the_text() {
        assert_eq!(version("v0.2.17").to_string(), "0.2.17");
        assert_eq!(version("Pi GPUI 1.4.0 (build 3)").to_string(), "1.4.0");
        assert_eq!(Version::find_in("no version here"), None);
    }

    #[test]
    fn newer_published_releases_newest_first() {
        let found = newer_releases(&releases(), version("0.1.0"), "-aarch64.zip");
        let versions: Vec<String> = found
            .iter()
            .map(|release| release.version.to_string())
            .collect();
        // 0.3.0 is a prerelease, and 0.1.0 is not newer than itself.
        assert_eq!(versions, ["0.2.1", "0.2.0"]);
        // An asset this platform cannot run is not offered.
        assert!(newer_releases(&releases(), version("0.1.0"), "-x86_64.zip").is_empty());
        assert!(newer_releases(&releases(), version("0.2.1"), "-aarch64.zip").is_empty());
    }

    #[test]
    fn the_staged_app_sits_beside_the_running_one() {
        let bundle = Path::new("/Applications/Pi GPUI.app");
        assert_eq!(
            staged_path(bundle).unwrap(),
            Path::new("/Applications/.Pi GPUI.app.update")
        );
        assert!(staged_path(Path::new("/")).is_err());
    }

    #[test]
    fn a_path_in_a_shell_command_is_quoted() {
        assert_eq!(shell_quote(Path::new("/a b/c")), "'/a b/c'");
        // A quote inside cannot end the quoting.
        assert_eq!(shell_quote(Path::new("/it's")), r"'/it'\''s'");
    }

    #[test]
    fn a_status_says_what_it_is_about() {
        assert_eq!(Status::Idle.json(), json!({ "state": "idle" }));
        assert_eq!(
            Status::Ready(version("0.2.18")).json(),
            json!({ "state": "ready", "version": "0.2.18" })
        );
        assert_eq!(
            Status::Failed("no network".to_owned()).json(),
            json!({ "state": "failed", "message": "no network" })
        );
    }

    #[test]
    fn the_repository_is_a_plain_owner_and_name() {
        // It goes into an API URL and an About link, so a scheme or a `.git`
        // suffix would break both.
        let repository = repository();
        assert_eq!(repository.matches('/').count(), 1, "{repository}");
        assert!(!repository.contains("://"), "{repository}");
        assert_eq!(repository_url(), format!("https://github.com/{repository}"));
    }
}
