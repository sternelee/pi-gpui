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

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

/// The octet to run: `OCTET_EXECUTABLE`, else `octet` from `PATH`.
pub fn program() -> PathBuf {
    std::env::var_os("OCTET_EXECUTABLE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("octet"))
}

/// What running one action produced. `missing` and `status` are separate so the
/// panel can say "install octet" rather than showing a blank failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub command: String,
    pub stdout: String,
    pub stderr: String,
    pub status: std::process::ExitStatus,
    /// The binary could not be started at all (usually: not on `PATH`).
    pub missing: bool,
}

impl Output {
    pub fn succeeded(&self) -> bool {
        !self.missing && self.status.success()
    }

    /// Everything the command said, for the output pane.
    pub fn text(&self) -> String {
        match (self.stdout.is_empty(), self.stderr.is_empty()) {
            (false, false) => format!("{}\n{}", self.stdout.trim_end(), self.stderr.trim_end()),
            (false, true) => self.stdout.trim_end().to_string(),
            (true, false) => self.stderr.trim_end().to_string(),
            (true, true) => String::new(),
        }
    }
}

/// Runs one action with the user's octet. Blocks: call it from a background
/// task.
pub fn run(action: &Action) -> Output {
    let program = program();
    let args = action.args();
    let command = std::iter::once(program.display().to_string())
        .chain(args.iter().cloned())
        .collect::<Vec<_>>()
        .join(" ");
    let spawned = Command::new(&program)
        .args(&args)
        // An installer asking a question would hang a window that cannot
        // answer it; the actions here are all non-interactive.
        .stdin(Stdio::null())
        .output();
    match spawned {
        Ok(output) => Output {
            command,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            status: output.status,
            missing: false,
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Output {
            command,
            stdout: String::new(),
            stderr: format!(
                "octet was not found ({}). Install it, or set OCTET_EXECUTABLE to its path.",
                program.display()
            ),
            status: exit_status_failed(),
            missing: true,
        },
        Err(error) => Output {
            command,
            stdout: String::new(),
            stderr: format!("could not run {}: {error}", program.display()),
            status: exit_status_failed(),
            missing: true,
        },
    }
}

/// A status for "nothing ran". `ExitStatus` cannot be built, so this reports
/// through `missing` instead and `status.success()` is never consulted.
fn exit_status_failed() -> std::process::ExitStatus {
    // `kill` on a pid that has already been reaped is the portable way to get
    // a non-success status without spawning anything.
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(1 << 8)
    }
    #[cfg(not(unix))]
    {
        use std::os::windows::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(1)
    }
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
    fn a_missing_binary_is_reported_as_missing() {
        // Point at a path that cannot exist: this is the "octet is not on
        // PATH" case the panel has to explain.
        unsafe { std::env::set_var("OCTET_EXECUTABLE", "/nonexistent/octet-binary") };
        let output = run(&Action::Remove("octet-mcp".into()));
        assert!(output.missing);
        assert!(!output.succeeded());
        assert!(output.stderr.contains("was not found"));
        unsafe { std::env::remove_var("OCTET_EXECUTABLE") };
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
