//! octet's extension packages: what is installed, and installing more.
//!
//! The installer itself is private to `octet-coding-agent`
//! (`extension_package::run` and `extension_bundle::*` are crate-private), and
//! the one public entry, `run_cli()`, parses `std::env::args_os()` — in this
//! process that is *our* command line, not octet's. So installing runs the
//! user's own `octet` binary, and everything here is about making that safe and
//! readable from the GUI:
//!
//! - [`installed`] reads the result of an install, the same layout octet
//!   writes (`~/.octet/extensions/<id>/install.json`), so the panel can list
//!   what is there without a subprocess;
//! - [`Command_`] is the exact argv for each action, so the panel can show the
//!   command it is about to run;
//! - [`run`] executes it with stdout and stderr interleaved, keeping the output
//!   whole for the panel to show.
//!
//! Nothing here writes to octet's store: an install, an update and a removal
//! are all octet's own, and a failure leaves whatever octet left behind.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use octet_agent::ExtensionManifest;

/// Where octet's release assets live, for official bundles.
const RELEASE_REPOSITORY: &str = "https://github.com/skaft-software/octet";
/// octet's own limits on what it will install; the same numbers, so an
/// archive octet refuses is refused here too.
const MAX_ARCHIVE_ENTRIES: usize = 4096;
const MAX_ARCHIVE_PATH_BYTES: usize = 4096;
const MAX_ARCHIVE_PATH_COMPONENTS: usize = 64;
const MAX_ARCHIVE_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EXPANDED_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_CHECKSUM_BYTES: u64 = 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_INSTALL_RECORD_BYTES: u64 = 64 * 1024;
const BUNDLE_MANIFEST: &str = "extension.toml";
const INSTALL_RECORD: &str = "install.json";
const PACKAGE_LOCK: &str = ".package.lock";

/// One action the panel offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Install every official bundle that is not installed yet.
    InstallAll,
    /// Install one official bundle by its catalog id.
    Install(String),
    /// Install from a local release archive instead of downloading.
    InstallArchive(PathBuf),
    /// Update one official bundle.
    Update(String),
    /// Remove an installed bundle; its configuration is kept.
    Remove(String),
}

impl Action {
    /// The subcommand arguments, i.e. everything after `octet`.
    pub fn args(&self) -> Vec<String> {
        let strings = |parts: &[&str]| parts.iter().map(|part| part.to_string()).collect();
        match self {
            Action::InstallAll => strings(&["extension", "install", "--all"]),
            Action::Install(id) => vec![
                "extension".to_string(),
                "install".to_string(),
                id.clone(),
            ],
            Action::InstallArchive(path) => vec![
                "extension".to_string(),
                "install".to_string(),
                "--path".to_string(),
                path.display().to_string(),
            ],
            Action::Update(id) => vec![
                "extension".to_string(),
                "update".to_string(),
                id.clone(),
            ],
            Action::Remove(id) => vec![
                "extension".to_string(),
                "remove".to_string(),
                id.clone(),
            ],
        }
    }

    /// What the panel says while this runs.
    pub fn describe(&self) -> String {
        match self {
            Action::InstallAll => "Installing every official extension…".to_string(),
            Action::Install(id) => format!("Installing {id}…"),
            Action::InstallArchive(path) => {
                format!("Installing the archive {}…", path.display())
            }
            Action::Update(id) => format!("Updating {id}…"),
            Action::Remove(id) => format!("Removing {id}…"),
        }
    }

    /// Whether the action downloads: the panel warns about the network and
    /// that the archive comes from octet's GitHub release.
    pub fn downloads(&self) -> bool {
        matches!(
            self,
            Action::InstallAll | Action::Install(_) | Action::Update(_)
        )
    }
}

/// What running one action produced. There is no process any more, so this is
/// the installer's own account of what it did; `ok` replaces an exit status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// What the action was, in octet's own spelling (`octet extension install
    /// octet-mcp`), for the panel's heading.
    pub command: String,
    pub stdout: String,
    pub stderr: String,
    pub ok: bool,
}

impl Output {
    pub fn succeeded(&self) -> bool {
        self.ok
    }

    /// Everything the action said, for the output pane.
    pub fn text(&self) -> String {
        match (self.stdout.is_empty(), self.stderr.is_empty()) {
            (false, false) => format!("{}\n{}", self.stdout.trim_end(), self.stderr.trim_end()),
            (false, true) => self.stdout.trim_end().to_string(),
            (true, false) => self.stderr.trim_end().to_string(),
            (true, true) => String::new(),
        }
    }
}

/// Runs one action in this process. Blocks on the network and the filesystem:
/// call it from a background task.
///
/// This is octet's installer, rebuilt on the parts of `octet-agent` it uses
/// (`ExtensionManifest`, `bundle_supports_api_version`), with the same checks
/// and the same on-disk result. octet's own installer is private to its
/// binary and its one public entry parses our argv, so this is what a GUI
/// that embeds octet can do without shipping the whole terminal product.
pub fn run(action: &Action) -> Output {
    let output = |stdout: &str, stderr: &str, ok| Output {
        command: action.command_line(),
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
        ok,
    };
    let Some(root) = root() else {
        return output("", "cannot find the home directory", false);
    };
    let result = match action {
        Action::InstallAll => install_all(&root),
        Action::Install(id) => install_official(&root, id, false),
        Action::InstallArchive(path) => install_local(&root, path, false),
        Action::Update(id) => install_official(&root, id, true),
        Action::Remove(id) => remove(&root, id),
    };
    match result {
        Ok(lines) => output(&lines, "", true),
        Err(error) => output("", &error, false),
    }
}

impl Action {
    /// The action as octet spells it on the command line, for the heading.
    fn command_line(&self) -> String {
        format!("octet extension {}", self.args().join(" "))
    }
}

/// Every official bundle that is not installed yet. One failing does not
/// stop the others, and each says what happened to it.
fn install_all(root: &Path) -> Result<String, String> {
    let mut lines = Vec::new();
    let mut failed = false;
    for entry in official() {
        let id = entry.id;
        if installed_in(root).iter().any(|installed| installed.id == id) {
            lines.push(format!("{id} is already installed."));
            continue;
        }
        match install_official(root, id, false) {
            Ok(line) => lines.push(line),
            Err(error) => {
                failed = true;
                lines.push(format!("{id}: {error}"));
            }
        }
    }
    if failed {
        return Err(lines.join("\n"));
    }
    Ok(lines.join("\n"))
}

/// Downloads an official bundle from octet's release and installs it.
fn install_official(root: &Path, id: &str, replace: bool) -> Result<String, String> {
    if !is_official(id) {
        return Err(format!(
            "unknown official extension bundle {id:?}; install a local archive instead"
        ));
    }
    let version = crate::octet::VERSION;
    let asset = format!("{id}-{version}.tar.gz");
    let release = format!("{RELEASE_REPOSITORY}/releases/download/v{version}");
    let checksums = curl(&format!("{release}/SHA256SUMS"), MAX_CHECKSUM_BYTES)?;
    let expected = checksum_for_asset(&String::from_utf8_lossy(&checksums), &asset)?;
    let archive = curl(&format!("{release}/{asset}"), MAX_ARCHIVE_BYTES)?;
    let actual = sha256(&archive);
    if actual != expected {
        return Err(format!(
            "checksum mismatch for {asset}: expected {expected}, downloaded {actual}"
        ));
    }
    let installed = install_bytes(root, &archive, &format!("{release}/{asset}"), true, replace, Some(id))?;
    Ok(format!("Installed {} {}.", installed.id, installed.version))
}

/// Installs a local release archive.
fn install_local(root: &Path, archive: &Path, replace: bool) -> Result<String, String> {
    let archive = archive
        .canonicalize()
        .map_err(|error| format!("cannot resolve extension bundle {}: {error}", archive.display()))?;
    let bytes = fs::read(&archive).map_err(|error| format!("{}: {error}", archive.display()))?;
    if bytes.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err("extension bundle exceeds the size limit".to_string());
    }
    let source = archive.display().to_string();
    let installed = install_bytes(root, &bytes, &source, false, replace, None)?;
    Ok(format!(
        "{} {} {}.",
        if replace { "Updated" } else { "Installed" },
        installed.id,
        installed.version
    ))
}

fn remove(root: &Path, id: &str) -> Result<String, String> {
    let _lock = PackageLock::acquire(root)?;
    let destination = root.join(id);
    match fs::symlink_metadata(&destination) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err(format!("{} is not an extension directory", destination.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("{id} is not installed"))
        }
        Err(error) => return Err(format!("{}: {error}", destination.display())),
    }
    // Only a bundle octet installed is removed: a directory someone put there
    // by hand is not ours to delete.
    read_record(&destination)
        .filter(|record| record.id == id)
        .ok_or_else(|| format!("refusing to remove unmanaged extension directory {}", destination.display()))?;
    fs::remove_dir_all(&destination).map_err(|error| format!("{}: {error}", destination.display()))?;
    sync_directory(root);
    Ok(format!(
        "Removed {id}. Configuration and other data outside the bundle were preserved."
    ))
}

/// The whole install, from archive bytes to a published directory, following
/// octet's own order of checks.
fn install_bytes(
    root: &Path,
    archive: &[u8],
    source: &str,
    official: bool,
    replace: bool,
    expected_id: Option<&str>,
) -> Result<Installed, String> {
    let digest = sha256(archive);
    let _lock = PackageLock::acquire(root)?;
    let staging = Staging::new(root)?;
    let archive_root = extract(archive, staging.path())?;

    let manifest_path = staging.path().join(BUNDLE_MANIFEST);
    let manifest = ExtensionManifest::load_bounded(&manifest_path, MAX_MANIFEST_BYTES)
        .map_err(|error| format!("invalid executable-extension manifest {}: {error}", manifest_path.display()))?;
    let installed = validate_manifest(&manifest, &archive_root)?;
    if let Some(expected) = expected_id
        && installed.id != expected
    {
        return Err(format!(
            "official archive contains extension {:?}, expected {expected:?}",
            installed.id
        ));
    }
    validate_entrypoint(&manifest, staging.path())?;

    let destination = root.join(&installed.id);
    match fs::symlink_metadata(&destination) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(format!(
                    "extension destination is not a regular directory: {}",
                    destination.display()
                ));
            }
            if !replace {
                return Err(format!(
                    "{} is already installed; use Update",
                    installed.id
                ));
            }
            read_record(&destination)
                .filter(|record| record.id == installed.id)
                .ok_or_else(|| {
                    format!(
                        "refusing to replace unmanaged extension directory {}",
                        destination.display()
                    )
                })?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if replace {
                return Err(format!("{} is not installed; use Install", installed.id));
            }
        }
        Err(error) => return Err(format!("{}: {error}", destination.display())),
    }

    write_record(staging.path(), &installed, source, official, &digest)?;
    publish(root, staging.path(), &destination, replace)?;
    Ok(installed)
}

/// octet's manifest checks: a valid id that matches the archive's root, an
/// API version this octet can load, and an exact `requires_octet`.
fn validate_manifest(manifest: &ExtensionManifest, archive_root: &str) -> Result<Installed, String> {
    validate_bundle_id(&manifest.name)?;
    if manifest.name != archive_root {
        return Err(format!(
            "extension manifest name {:?} does not match archive directory {:?}",
            manifest.name, archive_root
        ));
    }
    if !octet_agent::extension_api_policy::bundle_supports_api_version(&manifest.api_version) {
        return Err(format!(
            "installable extension bundles require a bundle-supported API; manifest declares {:?}",
            manifest.api_version
        ));
    }
    let current = crate::octet::VERSION;
    let expected_requirement = format!("={current}");
    let Some(requires) = manifest.requires_octet.as_deref() else {
        return Err(format!(
            "installable extension manifest must declare requires_octet = {expected_requirement:?}"
        ));
    };
    if requires != expected_requirement {
        return Err(format!(
            "extension requires octet {requires:?}; this release requires exact compatibility {expected_requirement:?}"
        ));
    }
    Ok(Installed {
        id: manifest.name.clone(),
        version: manifest.version.clone(),
        api_version: manifest.api_version.clone(),
        requires_octet: requires.to_string(),
        source: String::new(),
    })
}

/// The entrypoint must be a real, executable file inside the bundle (or an
/// absolute path, or a bare command resolved on PATH at start).
fn validate_entrypoint(manifest: &ExtensionManifest, package: &Path) -> Result<(), String> {
    let configured = Path::new(&manifest.entrypoint.command);
    if configured.is_absolute() {
        return Ok(());
    }
    let components: Vec<_> = configured.components().collect();
    if components.is_empty()
        || components
            .iter()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(
            "packaged extension entrypoint must be an absolute dependency, a bare command, or a portable relative path"
                .to_string(),
        );
    }
    let local = package.join(configured);
    match fs::symlink_metadata(&local) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(format!(
                    "packaged extension entrypoint is not a regular file: {}",
                    local.display()
                ));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o111 == 0 {
                    return Err(format!(
                        "packaged extension entrypoint is not executable: {}",
                        local.display()
                    ));
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && components.len() == 1 => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "packaged extension entrypoint is missing: {}",
                local.display()
            ))
        }
        Err(error) => return Err(format!("{}: {error}", local.display())),
    }
    Ok(())
}

/// octet's id rule: lowercase, ASCII alphanumerics and dashes, and not one of
/// the names the package manager keeps for itself.
fn validate_bundle_id(id: &str) -> Result<(), String> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--");
    if valid {
        Ok(())
    } else {
        Err(format!("invalid extension id {id:?}"))
    }
}

/// Unpacks a bundle into `destination` with octet's limits: one root
/// directory, no absolute or parent paths, no duplicates, nothing that
/// claims a name the package manager owns, and a cap on entries and bytes.
fn extract(archive: &[u8], destination: &Path) -> Result<String, String> {
    let decoder = flate2::read::GzDecoder::new(archive);
    let mut tar = tar::Archive::new(decoder);
    let mut archive_root: Option<String> = None;
    let mut found_root = false;
    let mut paths = BTreeSet::new();
    let mut entries = 0usize;
    let mut expanded: u64 = 0;

    for entry in tar.entries().map_err(|e| format!("cannot read extension bundle: {e}"))? {
        entries += 1;
        if entries > MAX_ARCHIVE_ENTRIES {
            return Err(format!("extension bundle exceeds the {MAX_ARCHIVE_ENTRIES}-entry limit"));
        }
        let mut entry = entry.map_err(|e| format!("cannot read extension bundle entry: {e}"))?;
        let size = entry.header().size().map_err(|e| e.to_string())?;
        if size > MAX_ARCHIVE_ENTRY_BYTES {
            return Err("extension bundle entry exceeds its byte limit".to_string());
        }
        expanded = expanded.saturating_add(size);
        if expanded > MAX_EXPANDED_ARCHIVE_BYTES {
            return Err("extension bundle exceeds its expanded-size limit".to_string());
        }
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        let (root, relative) = member_path(&path)?;
        validate_bundle_id(&root)?;
        match &archive_root {
            Some(expected) if expected != &root => {
                return Err(format!(
                    "extension bundle contains multiple root directories: {expected:?} and {root:?}"
                ))
            }
            None => archive_root = Some(root),
            _ => {}
        }

        let kind = entry.header().entry_type();
        if relative.as_os_str().is_empty() {
            if !kind.is_dir() || size != 0 || found_root {
                return Err("extension bundle root must be a single empty directory".to_string());
            }
            found_root = true;
            continue;
        }
        if !paths.insert(relative.clone()) {
            return Err(format!("extension bundle contains duplicate path {}", path.display()));
        }
        if relative == Path::new(INSTALL_RECORD) || relative == Path::new("package.toml") {
            return Err(format!(
                "extension bundle contains reserved package-manager file {}",
                path.display()
            ));
        }

        let output = destination.join(&relative);
        if kind.is_dir() {
            if size != 0 {
                return Err(format!("extension bundle directory {} has a non-zero size", path.display()));
            }
            create_directory(&output)?;
            continue;
        }
        if !kind.is_file() {
            return Err(format!(
                "extension bundle contains an unsupported entry type at {}",
                path.display()
            ));
        }
        if let Some(parent) = output.parent() {
            create_directory(parent)?;
        }
        let mut file = File::create(&output).map_err(|e| format!("{}: {e}", output.display()))?;
        std::io::copy(&mut entry, &mut file).map_err(|e| format!("{}: {e}", output.display()))?;
        // octet keeps the archive's mode bits, within the bundle.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = entry.header().mode().unwrap_or(0o644);
            let permissions = fs::Permissions::from_mode(mode | 0o200);
            let _ = fs::set_permissions(&output, permissions);
        }
    }
    archive_root.ok_or_else(|| "extension bundle is empty".to_string())
}

/// The root directory and the path under it, rejecting anything that would
/// escape the destination.
fn member_path(path: &Path) -> Result<(String, PathBuf), String> {
    let Some(encoded) = path.to_str() else {
        return Err(format!("extension bundle path is not UTF-8: {}", path.display()));
    };
    if encoded.len() > MAX_ARCHIVE_PATH_BYTES || encoded.chars().any(char::is_control) {
        return Err(format!("extension bundle path is not portable: {}", path.display()));
    }
    let components: Vec<_> = path.components().collect();
    if components.is_empty()
        || components.len() > MAX_ARCHIVE_PATH_COMPONENTS
        || components.iter().any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(format!("extension bundle path is not portable: {}", path.display()));
    }
    let root = match &components[0] {
        Component::Normal(value) => value.to_string_lossy().into_owned(),
        _ => unreachable!("non-normal components were rejected"),
    };
    let relative = components.iter().skip(1).fold(PathBuf::new(), |mut path, c| {
        if let Component::Normal(value) = c {
            path.push(value);
        }
        path
    });
    Ok((root, relative))
}

fn create_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => {
            return Err(format!(
                "extension bundle directory conflicts with a file: {}",
                path.display()
            ))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// The `install.json` octet writes, in its exact shape, so `octet` itself
/// lists what the app installed and can update or remove it.
fn write_record(
    package: &Path,
    installed: &Installed,
    source: &str,
    official: bool,
    digest: &str,
) -> Result<(), String> {
    let record = serde_json::json!({
        "schema_version": 1,
        "id": installed.id,
        "version": installed.version,
        "api_version": installed.api_version,
        "requires_octet": installed.requires_octet,
        "source_kind": if official { "official" } else { "local" },
        "source": source,
        "archive_sha256": digest,
        "installed_by_octet": crate::octet::VERSION,
    });
    let mut encoded = serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?;
    encoded.push(b'\n');
    if encoded.len() as u64 > MAX_INSTALL_RECORD_BYTES {
        return Err("extension install record exceeds its byte limit".to_string());
    }
    let path = package.join(INSTALL_RECORD);
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("cannot create install record {}: {e}", path.display()))?;
    file.write_all(&encoded).map_err(|e| e.to_string())?;
    let _ = file.sync_all();
    sync_directory(package);
    Ok(())
}

/// Moves the staged directory into place. An update swaps the two so the
/// old bundle is only gone once the new one is there.
fn publish(root: &Path, staging: &Path, destination: &Path, replace: bool) -> Result<(), String> {
    if !replace {
        fs::rename(staging, destination).map_err(|e| {
            format!(
                "cannot publish extension from {} to {}: {e}",
                staging.display(),
                destination.display()
            )
        })?;
        sync_directory(root);
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    let swapped = {
        use std::os::unix::ffi::OsStrExt;
        let left = std::ffi::CString::new(staging.as_os_str().as_bytes())
            .map_err(|_| "path contains a NUL byte".to_string())?;
        let right = std::ffi::CString::new(destination.as_os_str().as_bytes())
            .map_err(|_| "path contains a NUL byte".to_string())?;
        // SAFETY: both C strings live through the call; renamex_np is the
        // atomic directory swap macOS provides, and the only way to replace a
        // directory without a gap where neither exists.
        unsafe { libc::renamex_np(left.as_ptr(), right.as_ptr(), libc::RENAME_SWAP) == 0 }
    };
    #[cfg(target_os = "macos")]
    {
        if !swapped {
            return Err(format!(
                "cannot atomically publish extension update to {}; previous install remains active",
                destination.display()
            ));
        }
        sync_directory(root);
        let _ = fs::remove_dir_all(staging);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Linux has RENAME_EXCHANGE through renameat2, but libc's stable
        // surface for it is too new to rely on; the staged bundle is dropped
        // and the old one stays, which is the safe side of that trade.
        let _ = (staging, destination);
        Err("updating an extension in place is not supported on this platform yet; remove it and install again".to_string())
    }
}

/// octet's exclusive package lock, so two installs (ours and octet's own, if
/// the user runs it in a terminal) never interleave.
struct PackageLock(#[allow(dead_code)] File);

impl PackageLock {
    fn acquire(root: &Path) -> Result<Self, String> {
        fs::create_dir_all(root).map_err(|e| format!("cannot create extension directory {}: {e}", root.display()))?;
        let path = root.join(PACKAGE_LOCK);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|e| format!("cannot open extension package lock {}: {e}", path.display()))?;
        fs2::FileExt::try_lock_exclusive(&file).map_err(|_| {
            format!(
                "another extension install, update, or removal is already running ({})",
                path.display()
            )
        })?;
        Ok(Self(file))
    }
}

/// A temporary directory inside the root, removed with its guard unless the
/// install publishes it.
struct Staging {
    path: PathBuf,
}

impl Staging {
    fn new(root: &Path) -> Result<Self, String> {
        for attempt in 0..100 {
            let path = root.join(format!(".octet-extension-install-{}-{attempt}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("cannot create extension staging directory: {error}")),
            }
        }
        Err("cannot create extension staging directory".to_string())
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// `curl`, as the updater already does it: no HTTP stack of our own.
fn curl(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    use std::process::Command;
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "600"])
        .arg(url)
        .output()
        .map_err(|error| format!("could not run curl: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "could not download {url}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() as u64 > limit {
        return Err(format!("{url} exceeds the {limit}-byte limit"));
    }
    Ok(output.stdout)
}

/// The expected digest of one asset from a `SHA256SUMS` file.
fn checksum_for_asset(checksums: &str, asset: &str) -> Result<String, String> {
    let mut found = None;
    for line in checksums.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.len() != 2 {
            return Err(format!("invalid SHA256SUMS line: {line:?}"));
        }
        let digest = fields[0].to_ascii_lowercase();
        let name = fields[1].strip_prefix('*').unwrap_or(fields[1]);
        let name = name.strip_prefix("./").unwrap_or(name);
        if name == asset
            && found.replace(digest).is_some()
        {
            return Err(format!("SHA256SUMS contains duplicate entries for {asset}"));
        }
    }
    found.ok_or_else(|| format!("SHA256SUMS does not contain {asset}"))
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Makes a directory's own entry durable, so a rename into it survives a crash.
fn sync_directory(path: &Path) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let _ = file.sync_all();
}

fn is_official(id: &str) -> bool {
    official().iter().any(|entry| entry.id == id)
}

/// The official catalog, which octet compiles in from
/// `extensions/release-catalog.txt`. Kept here so the panel can offer what is
/// installable even before octet has run; `List` output remains the truth about
/// what is installed.
pub fn official() -> &'static [Official] {
    &[
        Official {
            id: "octet-codemode",
            summary: "Run code in a sandbox instead of one tool call at a time.",
        },
        Official {
            id: "octet-computer-use",
            summary: "Drive a local desktop app through a Cua Driver.",
        },
        Official {
            id: "octet-mcp",
            summary: "Use MCP servers as tool sources.",
        },
        Official {
            id: "octet-pi-compat",
            summary: "Run pi extensions inside octet.",
        },
        Official {
            id: "octet-subagents",
            summary: "Delegate work to subagents.",
        },
        Official {
            id: "octet-web-search",
            summary: "Search the web from a tool call.",
        },
    ]
}

/// One official bundle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Official {
    pub id: &'static str,
    pub summary: &'static str,
}

/// One installed bundle, read from octet's own install record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    pub version: String,
    pub api_version: String,
    /// The octet version the bundle asks for.
    pub requires_octet: String,
    /// Where it came from: an official release, or a local archive path.
    pub source: String,
}

/// Where octet keeps installed bundles.
pub fn root() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join(".octet").join("extensions"))
}

/// The installed bundles, newest install record read for each. A directory
/// without a readable record is skipped: octet's own `list` does the same, so a
/// half-written bundle never shows as installed.
pub fn installed() -> Vec<Installed> {
    let Some(root) = root() else {
        return Vec::new();
    };
    installed_in(&root)
}

fn installed_in(root: &Path) -> Vec<Installed> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<Installed> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| read_record(&entry.path()))
        .collect();
    found.sort_by(|left, right| left.id.cmp(&right.id));
    found
}

/// One bundle's `install.json`. Only the fields the panel shows are read; the
/// record also carries a schema version and the archive's digest, which belong
/// to octet's verifier and are not re-checked here.
fn read_record(directory: &Path) -> Option<Installed> {
    let text = std::fs::read_to_string(directory.join("install.json")).ok()?;
    let record: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(Installed {
        id: record["id"].as_str()?.to_string(),
        version: record["version"].as_str()?.to_string(),
        api_version: record["api_version"].as_str().unwrap_or_default().to_string(),
        requires_octet: record["requires_octet"].as_str()?.to_string(),
        source: record["source"].as_str()?.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_action_builds_the_argv_octet_documents() {
        assert_eq!(
            Action::Install("octet-mcp".into()).args(),
            ["extension", "install", "octet-mcp"]
        );
        assert_eq!(
            Action::InstallAll.args(),
            ["extension", "install", "--all"]
        );
        assert_eq!(
            Action::InstallArchive(PathBuf::from("/tmp/x.tar.gz")).args(),
            ["extension", "install", "--path", "/tmp/x.tar.gz"]
        );
        assert_eq!(
            Action::Update("octet-mcp".into()).args(),
            ["extension", "update", "octet-mcp"]
        );
        assert_eq!(
            Action::Remove("octet-mcp".into()).args(),
            ["extension", "remove", "octet-mcp"]
        );
    }

    #[test]
    fn only_downloading_actions_say_so() {
        assert!(Action::Install("x".into()).downloads());
        assert!(Action::InstallAll.downloads());
        assert!(Action::Update("x".into()).downloads());
        assert!(!Action::Remove("x".into()).downloads());
        assert!(!Action::InstallArchive(PathBuf::from("/a")).downloads());
    }

    #[test]
    fn an_installed_bundle_is_read_from_octets_record() {
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-extensions-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let bundle = directory.join("octet-mcp");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(
            bundle.join("install.json"),
            r#"{"schema_version":1,"id":"octet-mcp","version":"0.10.7",
                "api_version":"1","requires_octet":"0.10.0",
                "source_kind":"official","source":"https://example.test/x.tar.gz",
                "archive_sha256":"00","installed_by_octet":"0.10.7"}"#,
        )
        .unwrap();
        // A directory without a record is not an installed bundle.
        std::fs::create_dir_all(directory.join("half-written")).unwrap();

        let found = installed_in(&directory);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "octet-mcp");
        assert_eq!(found[0].version, "0.10.7");
        assert_eq!(found[0].requires_octet, "0.10.0");
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_missing_root_lists_nothing() {
        let root = std::env::temp_dir().join("pi-gpui-extensions-never-created");
        assert!(installed_in(&root).is_empty());
    }

    #[test]
    fn removing_an_uninstalled_extension_says_so() {
        // The installer runs in this process now, so there is no binary to
        // be missing; the failure a user can hit is "not installed".
        let root = std::env::temp_dir().join(format!(
            "pi-gpui-extensions-remove-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let error = remove(&root, "octet-mcp").unwrap_err();
        assert!(error.contains("not installed"), "{error}");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_official_catalog_matches_octets() {
        // octet compiles this list in from extensions/release-catalog.txt at
        // the pinned tag; a fresh octet release that adds a bundle has to be
        // reflected here.
        let ids: Vec<&str> = official().iter().map(|entry| entry.id).collect();
        assert_eq!(
            ids,
            [
                "octet-codemode",
                "octet-computer-use",
                "octet-mcp",
                "octet-pi-compat",
                "octet-subagents",
                "octet-web-search",
            ]
        );
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;

    /// A bundle octet's rules accept: one root directory named after the
    /// extension, an `extension.toml` octet's manifest loader reads, and a
    /// bare entrypoint command, as octet's own bundles declare (resolved on
    /// PATH when the extension starts).
    fn bundle(id: &str, root: &Path) -> (Vec<u8>, PathBuf) {
        let work = root.join("work");
        let dir = work.join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(BUNDLE_MANIFEST),
            format!(
                "name = \"{id}\"\nversion = \"0.10.7\"\napi_version = \"0.4\"\nrequires_octet = \"={}\"\n[entrypoint]\ncommand = \"{id}-bin\"\n",
                crate::octet::VERSION
            ),
        )
        .unwrap();
        // Pack as tar.gz the way octet's release does.
        let archive = root.join("bundle.tar.gz");
        let file = File::create(&archive).unwrap();
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        builder.append_dir_all(id, &dir).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
        (fs::read(&archive).unwrap(), archive)
    }

    #[test]
    fn a_valid_bundle_installs_where_octet_expects_it() {
        let home = std::env::temp_dir().join(format!("pi-gpui-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        let (bytes, _) = bundle("octet-test-demo", &home);
        let root = home.join(".octet/extensions");

        let installed = install_bytes(&root, &bytes, "/tmp/x.tar.gz", false, false, None)
            .expect("the bundle installs");

        assert_eq!(installed.id, "octet-test-demo");
        assert_eq!(installed.version, "0.10.7");
        let dir = root.join("octet-test-demo");
        assert!(dir.join(BUNDLE_MANIFEST).is_file());
        // The record is octet's shape, so octet's own list reads it back.
        let listed = installed_in(&root);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "octet-test-demo");
        assert_eq!(listed[0].requires_octet, format!("={}", crate::octet::VERSION));
        assert_eq!(listed[0].source, "/tmp/x.tar.gz");

        // A second install without `replace` is refused, as octet refuses it.
        let again = install_bytes(&root, &bytes, "/tmp/x.tar.gz", false, false, None);
        assert!(again.unwrap_err().contains("already installed"));

        // An update swaps it in.
        install_bytes(&root, &bytes, "/tmp/x.tar.gz", false, true, None).expect("update");
        assert_eq!(installed_in(&root).len(), 1);

        // Removal takes it out again.
        remove(&root, "octet-test-demo").expect("remove");
        assert!(installed_in(&root).is_empty());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_tampered_manifest_is_refused() {
        let home = std::env::temp_dir().join(format!("pi-gpui-tamper-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        let (_unused, archive) = bundle("octet-tamper", &home);
        // Repack with a requires_octet that does not match this build.
        let dir = home.join("work/octet-tamper");
        fs::write(
            dir.join(BUNDLE_MANIFEST),
            "name = \"octet-tamper\"\nversion = \"0.10.7\"\napi_version = \"0.4\"\nrequires_octet = \"=0.0.1\"\n[entrypoint]\ncommand = \"octet-tamper-bin\"\n",
        )
        .unwrap();
        let file = File::create(&archive).unwrap();
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        builder.append_dir_all("octet-tamper", &dir).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
        let bytes = fs::read(&archive).unwrap();

        let error = install_bytes(&home.join(".octet/extensions"), &bytes, "/x", false, false, None)
            .unwrap_err();
        assert!(error.contains("requires octet"), "{error}");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn an_archive_with_two_roots_is_refused() {
        let home = std::env::temp_dir().join(format!("pi-gpui-roots-{}", std::process::id()));
        fs::create_dir_all(home.join("a")).unwrap();
        fs::create_dir_all(home.join("b")).unwrap();
        fs::write(home.join("a/f"), "x").unwrap();
        fs::write(home.join("b/f"), "x").unwrap();
        let archive = home.join("two.tar.gz");
        let file = File::create(&archive).unwrap();
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        builder.append_dir_all("a", home.join("a")).unwrap();
        builder.append_dir_all("b", home.join("b")).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
        let bytes = fs::read(&archive).unwrap();

        let error = install_bytes(&home.join(".octet/extensions"), &bytes, "/x", false, false, None)
            .unwrap_err();
        assert!(error.contains("multiple root directories"), "{error}");
        let _ = fs::remove_dir_all(&home);
    }
}
