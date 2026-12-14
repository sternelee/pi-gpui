//! pi extensions, installed by pi's own package manager.
//!
//! The app runs octet, not pi, and octet does not load pi extensions by
//! itself: `octet-pi-compat` does, and it mirrors this machine's pi setup -
//! `packages` in pi's `settings.json`, the files under the agent directory.
//! pi is the only thing that can put them there: a source is `npm:`, `git:`,
//! an archive or a local path, and resolving, fetching and unpacking it is
//! pi's package manager. Rebuilding that here would be a second copy of it
//! that drifts, so the panel runs the user's own `pi` - the same rule
//! `docs/OCTET_BACKEND.md` sets for the octet CLI: no library entry point,
//! run the binary and show what it said.
//!
//! Nothing here installs octet bundles (that is `extensions.rs`), and nothing
//! here enables anything: installing a pi extension records it in pi's
//! settings, and `octet-pi-compat` picks it up the next time it runs.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use super::extensions::Output;

/// npm resolution, a git clone and a checkout on a slow link all fit; a
/// package that takes longer than this is a hung one.
const PI_TIMEOUT: Duration = Duration::from_secs(600);

/// One entry of pi's `packages`, as pi spells it: `npm:pi-btw`,
/// `git:github.com/you/ext`, `./local/path`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub source: String,
}

/// pi's agent directory: `PI_CODING_AGENT_DIR`, else `~/.pi/agent`, the same
/// order `crate::sessions` uses for its sessions.
pub fn agent_directory() -> Option<PathBuf> {
    std::env::var_os("PI_CODING_AGENT_DIR")
        .map(PathBuf::from)
        .or_else(|| crate::sessions::home_directory().map(|home| home.join(".pi/agent")))
}

/// The `pi` this machine runs, looked up the way the login shell would.
///
/// This can start a shell, so call it from a background task, never in a
/// render.
pub fn executable() -> Option<PathBuf> {
    crate::platform::find_executable("pi")
}

/// What `pi list` would print: the packages in pi's own settings.
pub fn installed() -> Vec<Entry> {
    agent_directory()
        .map(|directory| installed_in(&directory))
        .unwrap_or_default()
}

/// The `packages` of one agent directory's `settings.json`.
fn installed_in(directory: &std::path::Path) -> Vec<Entry> {
    let Ok(text) = std::fs::read_to_string(directory.join("settings.json")) else {
        return Vec::new();
    };
    let Ok(settings) = serde_json::from_str::<serde_json::Value>(&text) else {
        // A settings file we cannot parse is pi's to complain about, not ours
        // to overwrite: the panel shows an empty list and the install action
        // still runs.
        return Vec::new();
    };
    settings["packages"]
        .as_array()
        .map(|packages| {
            packages
                .iter()
                .filter_map(|source| source.as_str())
                .map(|source| Entry {
                    source: source.to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Installs one source: `pi install npm:pi-btw`.
pub fn install(source: &str) -> Output {
    run(&["install", source])
}

/// Removes one source: `pi remove npm:pi-btw`.
pub fn remove(source: &str) -> Output {
    run(&["remove", source])
}

/// Runs `pi <arguments>`, with the PATH its own `node` needs.
fn run(arguments: &[&str]) -> Output {
    let command = format!("pi {}", arguments.join(" "));
    let Some(pi) = executable() else {
        return Output {
            command,
            stdout: String::new(),
            stderr: "pi is not on PATH: install pi, or make it visible to this app".to_string(),
            ok: false,
        };
    };
    let mut child = Command::new(&pi);
    child
        .args(arguments)
        // Never ask about a project the app did not choose: the package goes
        // into pi's user settings, which is what pi-compat mirrors.
        .arg("--no-approve")
        .env("PATH", crate::platform::path_with_executable_dir(&pi));
    match crate::platform::run_with_timeout(&mut child, PI_TIMEOUT) {
        Ok(stdout) => Output {
            command,
            stdout,
            stderr: String::new(),
            ok: true,
        },
        Err(error) => Output {
            command,
            stdout: String::new(),
            stderr: error,
            ok: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// pi's settings, as the panel reads them: the order pi wrote is the order
    /// the list shows, and a value that is not a string is not an entry.
    #[test]
    fn the_packages_are_read_in_the_order_pi_wrote_them() {
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-pi-extensions-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).expect("create the test directory");
        std::fs::write(
            directory.join("settings.json"),
            r#"{
                "packages": ["npm:pi-btw", 7, "git:github.com/you/ext", "./local/ext"],
                "theme": "system"
            }"#,
        )
        .expect("write the test settings");

        let entries = installed_in(&directory);

        let sources: Vec<&str> = entries.iter().map(|entry| entry.source.as_str()).collect();
        assert_eq!(
            sources,
            ["npm:pi-btw", "git:github.com/you/ext", "./local/ext"]
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A settings file that is missing or unreadable is an empty list, not a
    /// panic and not a reason to refuse the install action.
    #[test]
    fn no_settings_is_an_empty_list() {
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-pi-extensions-empty-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).expect("create the test directory");
        assert!(installed_in(&directory).is_empty());
        let _ = std::fs::remove_dir_all(&directory);
    }
}
