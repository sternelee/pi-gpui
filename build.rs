//! Bakes the GitHub repository the app was built from into the binary.
//!
//! The updater asks GitHub Releases of one repository, and the About links
//! open it. Hard-coding that owner/repo meant a fork silently checked the
//! upstream's releases and updated itself to somebody else's build. The
//! repository is therefore read from the checkout's `origin` remote at build
//! time — an installed app has no `.git` to read at runtime.
//!
//! `PI_GPUI_REPOSITORY` overrides the result, for a build from a tarball or a
//! CI checkout whose remote is not the release repository. When neither is
//! available the fallback keeps the build reproducible.
//!
//! On Windows the app icon and its name live inside the `.exe` too: Explorer,
//! the taskbar and Task Manager read them from there, and gpui loads the
//! window icon from the same resource. Other systems need nothing for that
//! (the macOS bundle and the Linux desktop entry carry their own icons).

use std::process::Command;

/// Where the app is published when nothing else says otherwise.
const FALLBACK: &str = "bytesbay/pi-gpui";

fn main() {
    let repository = std::env::var("PI_GPUI_REPOSITORY")
        .ok()
        .filter(|value| is_owner_repo(value))
        .or_else(remote_repository)
        .unwrap_or_else(|| FALLBACK.to_string());

    println!("cargo:rustc-env=PI_GPUI_REPOSITORY={repository}");

    // The remote rarely changes, but a checkout that switches forks should
    // rebuild the baked-in value rather than keep the old one.
    println!("cargo:rerun-if-env-changed=PI_GPUI_REPOSITORY");
    println!("cargo:rerun-if-changed=.git/config");
    println!("cargo:rerun-if-changed=.git/HEAD");

    println!("cargo:rerun-if-changed=resources/windows/pi-gpui.ico");
    #[cfg(target_os = "windows")]
    {
        let mut resource = winresource::WindowsResource::new();
        // Resource id 1 by default, which is the one gpui asks for.
        resource.set_icon("resources/windows/pi-gpui.ico");
        resource.set("ProductName", "Pi GPUI");
        resource.set("FileDescription", "Pi GPUI");
        if let Err(error) = resource.compile() {
            panic!("could not put the icon into the .exe: {error}");
        }
    }
}

/// `origin`'s GitHub owner/repo, if this checkout has one.
fn remote_repository() -> Option<String> {
    let url = git_remote_url()?;
    parse_github(&url)
}

fn git_remote_url() -> Option<String> {
    let output = Command::new("git")
        .args(["config", "--get", "remote.origin.url"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let url = String::from_utf8(output.stdout).ok()?;
    let url = url.trim();
    (!url.is_empty()).then(|| url.to_string())
}

/// The owner/repo in a GitHub remote URL, in any of the forms git accepts:
/// `https://github.com/o/r.git`, `git@github.com:o/r.git`,
/// `ssh://git@github.com/o/r`. A remote on another host is not one.
fn parse_github(url: &str) -> Option<String> {
    // Strip the scheme, then any `user@` in front of the host: git accepts
    // `git@github.com:owner/repo` and `ssh://git@github.com/owner/repo` alike.
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("ssh://"))
        .or_else(|| url.strip_prefix("git://"))
        .or_else(|| url.strip_prefix("ssh+git://"))
        .unwrap_or(url);
    let rest = rest.rsplit_once('@').map_or(rest, |(_, rest)| rest);

    // A URL keeps its path after the host and a slash; the scp-like form keeps
    // it after the host and a colon.
    let path = match rest.split_once('/') {
        Some(("github.com", path)) => path.to_string(),
        _ => rest.split_once(':')?.1.to_string(),
    };
    let path = path.trim_start_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut parts = path.split('/');
    let owner = parts.next().filter(|part| !part.is_empty())?;
    let repo = parts.next().filter(|part| !part.is_empty())?;
    is_owner_repo(&format!("{owner}/{repo}")).then(|| format!("{owner}/{repo}"))
}

/// Whether a value looks like a GitHub `owner/repo` and nothing else: what goes
/// into an API URL must not be able to change its shape.
fn is_owner_repo(value: &str) -> bool {
    let Some((owner, repo)) = value.split_once('/') else {
        return false;
    };
    !owner.is_empty()
        && !repo.is_empty()
        && !repo.contains('/')
        && [owner, repo].iter().all(|part| {
            part.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
}
