//! octet's own CLI, run as a subprocess.
//!
//! Sign-in, sign-out, extension installs and updates live in octet's product
//! layer, which is private to the `octet` binary. The GUI drives them through
//! that binary — never by writing octet's credential store or package layout
//! itself — and shows what it printed.

use std::path::PathBuf;
use std::process::Command;

/// One octet command line, ready to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Octet {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// The octet to drive: `OCTET_EXECUTABLE`, else `octet` from `PATH`.
pub fn program() -> PathBuf {
    std::env::var_os("OCTET_EXECUTABLE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("octet"))
}

impl Octet {
    fn new(args: &[&str]) -> Self {
        Self {
            program: program(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
        }
    }

    /// `octet --login <provider>`, octet's own subscription sign-in.
    pub fn login(provider: &str) -> Self {
        Self::new(&["--login", provider])
    }

    /// `octet --logout <provider>`.
    pub fn logout(provider: &str) -> Self {
        Self::new(&["--logout", provider])
    }

    /// `octet extension install <spec>`, for an extension name or a package.
    pub fn extension_install(spec: &str) -> Self {
        Self::new(&["extension", "install", spec])
    }

    /// `octet update`, which updates the agent itself.
    pub fn update() -> Self {
        Self::new(&["update"])
    }

    /// The command line as one string, for a panel that shows and copies it.
    pub fn display(&self) -> String {
        let mut parts = vec![self.program.display().to_string()];
        parts.extend(self.args.iter().cloned());
        parts.join(" ")
    }

    /// Runs it, keeping stdout and stderr in arrival order.
    pub fn run(&self) -> std::io::Result<std::process::Output> {
        Command::new(&self.program)
            .args(&self.args)
            // octet's CLI is a TUI when it has a terminal; without one it
            // reports and exits instead of drawing.
            .env("TERM", "dumb")
            .output()
    }
}

/// The text an output shows: stdout, then stderr, trimmed.
pub fn report(output: &std::process::Output) -> String {
    let mut text = String::new();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stdout.trim().is_empty() {
        text.push_str(stdout.trim_end());
    }
    if !stderr.trim().is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(stderr.trim_end());
    }
    if text.is_empty() {
        text = if output.status.success() {
            "Done.".to_string()
        } else {
            format!("octet exited with {}", output.status)
        };
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commands_are_octets_own() {
        assert_eq!(Octet::login("anthropic").args, ["--login", "anthropic"]);
        assert_eq!(Octet::logout("anthropic").args, ["--logout", "anthropic"]);
        assert_eq!(
            Octet::extension_install("octet-pi-compat").args,
            ["extension", "install", "octet-pi-compat"]
        );
        assert_eq!(Octet::update().args, ["update"]);
        assert_eq!(Octet::update().display(), "octet update");
    }

    #[test]
    fn a_missing_binary_is_an_error_not_a_panic() {
        let mut command = Octet::update();
        command.program = PathBuf::from("/nonexistent/octet-for-tests");
        assert!(command.run().is_err());
    }
}
