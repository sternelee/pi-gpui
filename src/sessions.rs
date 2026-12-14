//! Read-only access to pi's session files: where they live, short summaries for
//! the sidebar and pi-gui's single-writer leases. Never writes into pi's data.
//!
//! All functions block on the filesystem; call them from a background task.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "windows"))]
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::Value;

/// pi-gui refreshes its leases every minute and treats them as stale after five.
const LEASE_TTL: Duration = Duration::from_secs(5 * 60);
const TITLE_MAX_CHARS: usize = 80;

#[derive(Clone, Debug)]
pub struct SessionSummary {
    pub path: PathBuf,
    pub title: String,
    pub modified: SystemTime,
}

/// The sidebar's list. On the octet backend it comes from octet's own store;
/// The plugin API reads the same list.
pub fn list_for_sidebar(workspace: &Path, limit: usize) -> Vec<SessionSummary> {
    if crate::octet::enabled() {
        return octet_summaries(workspace, limit);
    }
    list_sessions(workspace, limit)
}

/// octet's sessions as sidebar rows. The store records no file mtime the
/// sidebar can sort by, so the last entry's timestamp stands in for it; a
/// session octet wrote but never appended to keeps the file's mtime.
fn octet_summaries(workspace: &Path, limit: usize) -> Vec<SessionSummary> {
    crate::octet::sessions::list(workspace)
        .into_iter()
        .take(limit)
        .map(|session| {
            let fallback = fs::metadata(&session.path)
                .and_then(|metadata| metadata.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            SessionSummary {
                modified: session
                    .updated_unix_ms
                    .and_then(|ms| SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(ms)))
                    .unwrap_or(fallback),
                path: session.path,
                title: session.title,
            }
        })
        .collect()
}

/// The most recently modified sessions whose header `cwd` is `workspace`.
/// Sessions without a user message and without a name are skipped: pi creates
/// them, but there is nothing to resume.
pub fn list_sessions(workspace: &Path, limit: usize) -> Vec<SessionSummary> {
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for directory in session_directories(workspace) {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .is_none_or(|extension| extension != "jsonl")
            {
                continue;
            }
            let Ok(modified) = entry.metadata().and_then(|metadata| metadata.modified()) else {
                continue;
            };
            if seen.insert(path.clone()) {
                candidates.push((path, modified));
            }
        }
    }
    candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.1));

    candidates
        .into_iter()
        .filter_map(|(path, modified)| {
            let title = read_title(&path, workspace)?;
            Some(SessionSummary {
                path,
                title,
                modified,
            })
        })
        .take(limit)
        .collect()
}

/// Mirrors pi's lookup order: `PI_CODING_AGENT_SESSION_DIR`, the project and
/// global `sessionDir` settings, then `<agent dir>/sessions`. Sessions are
/// normally grouped in a per-workspace subdirectory; a custom directory may be
/// flat, so both locations are scanned and filtered by the header `cwd`.
pub fn session_directories(workspace: &Path) -> Vec<PathBuf> {
    let agent_directory = std::env::var_os("PI_CODING_AGENT_DIR")
        .map(PathBuf::from)
        .or_else(|| home_directory().map(|home| home.join(".pi/agent")));

    let base = std::env::var_os("PI_CODING_AGENT_SESSION_DIR")
        .map(PathBuf::from)
        .or_else(|| setting_session_dir(&workspace.join(".pi/settings.json")))
        .or_else(|| {
            agent_directory
                .as_ref()
                .and_then(|directory| setting_session_dir(&directory.join("settings.json")))
        })
        .or_else(|| agent_directory.map(|directory| directory.join("sessions")));

    let Some(base) = base else {
        return Vec::new();
    };
    let base = if base.is_relative() {
        workspace.join(base)
    } else {
        base
    };
    vec![base.join(encode_workspace(workspace)), base]
}

fn setting_session_dir(settings_path: &Path) -> Option<PathBuf> {
    let settings: Value = serde_json::from_slice(&fs::read(settings_path).ok()?).ok()?;
    settings["sessionDir"].as_str().map(PathBuf::from)
}

/// `/Users/me/project` → `--Users-me-project--`, as documented in pi's session format.
fn encode_workspace(workspace: &Path) -> String {
    let path = workspace.to_string_lossy();
    let trimmed = path.trim_start_matches(['/', '\\']);
    format!("--{}--", trimmed.replace(['/', '\\', ':'], "-"))
}

/// Session name if one was set, otherwise the first user message. Only lines
/// that can matter are parsed as JSON, so large sessions stay cheap to scan.
fn read_title(path: &Path, workspace: &Path) -> Option<String> {
    let mut reader = BufReader::new(File::open(path).ok()?);
    let mut line = Vec::new();

    reader.read_until(b'\n', &mut line).ok()?;
    let header: Value = serde_json::from_slice(trim_line(&line)).ok()?;
    if header["type"] != "session" || !same_directory(header["cwd"].as_str()?, workspace) {
        return None;
    }

    let mut first_user_text: Option<String> = None;
    let mut session_name: Option<String> = None;
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let text = trim_line(&line);
        let is_session_info = contains(text, br#""type":"session_info""#);
        let is_user_message = first_user_text.is_none() && contains(text, br#""role":"user""#);
        if !is_session_info && !is_user_message {
            continue;
        }
        let Ok(entry) = serde_json::from_slice::<Value>(text) else {
            continue;
        };
        if entry["type"] == "session_info" {
            // The latest entry wins; an absent name clears an earlier one.
            session_name = entry["name"]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string);
        } else if entry["type"] == "message" && entry["message"]["role"] == "user" {
            first_user_text = Some(message_text(&entry["message"]));
        }
    }

    let title = session_name.or(first_user_text.map(|text| typed_text(&text)))?;
    Some(one_line(
        &crate::attachments::display_text(&title),
        TITLE_MAX_CHARS,
    ))
}

/// The sidebar title of a session file whose header `cwd` is `workspace`.
pub fn session_title(path: &Path, workspace: &Path) -> Option<String> {
    read_title(path, workspace)
}

/// Who else holds `session` open, according to pi-gui's lease convention.
/// pi itself does not prevent two writers, so this is the only signal we get.
pub fn foreign_lease_holder(session: &Path) -> Option<String> {
    let lease_path = PathBuf::from(format!("{}.lease", session.display()));
    let age = fs::metadata(&lease_path)
        .and_then(|metadata| metadata.modified())
        .ok()?
        .elapsed()
        .unwrap_or_default();
    if age > LEASE_TTL {
        return None;
    }
    let lease: Value = serde_json::from_slice(&fs::read(&lease_path).ok()?).ok()?;
    if let Some(pid) = lease["pid"].as_u64()
        && !process_is_alive(pid)
    {
        return None;
    }
    Some(
        lease["surface"]
            .as_str()
            .map_or_else(|| t!("hub-another-app"), str::to_string),
    )
}

#[cfg(not(target_os = "windows"))]
fn process_is_alive(pid: u64) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(target_os = "windows")]
fn process_is_alive(pid: u64) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // What GetExitCodeProcess reports while the process has not ended.
    const STILL_ACTIVE: u32 = 259;
    // SAFETY: the handle is closed before returning; the out-pointer is valid.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32) else {
            return false;
        };
        let mut code = 0;
        let alive = GetExitCodeProcess(process, &mut code).is_ok() && code == STILL_ACTIVE;
        let _ = CloseHandle(process);
        alive
    }
}

pub fn message_text(message: &Value) -> String {
    if let Some(text) = message["content"].as_str() {
        return text.to_string();
    }
    message["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The skills a sent message loads and the text after them. pi keeps a
/// message that used `/skill:name` with the skill's instructions in front,
/// each in a `<skill name="…" location="…">…</skill>` block.
pub fn split_skill_blocks(text: &str) -> (Vec<&str>, &str) {
    let mut names = Vec::new();
    let mut rest = text;
    loop {
        let Some(after) = rest.trim_start().strip_prefix("<skill name=\"") else {
            break;
        };
        let (Some(name_end), Some(block_end)) = (after.find('"'), after.find("\n</skill>")) else {
            break;
        };
        if name_end > block_end {
            break;
        }
        names.push(&after[..name_end]);
        rest = &after[block_end + "\n</skill>".len()..];
    }
    if names.is_empty() {
        (names, text)
    } else {
        (names, rest.trim_start())
    }
}

/// A sent message as it was typed: the skill instructions in front become
/// `/skill:name` again, unless the text already names the skill.
pub fn typed_text(text: &str) -> String {
    let (skills, rest) = split_skill_blocks(text);
    let mut typed = String::new();
    for skill in skills {
        let command = format!("/skill:{skill}");
        if !rest.contains(&command) {
            typed.push_str(&command);
            typed.push(' ');
        }
    }
    typed.push_str(rest);
    typed.trim_end().to_string()
}

pub fn one_line(text: &str, limit: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    match line.char_indices().nth(limit) {
        Some((index, _)) => format!("{}…", &line[..index]),
        None => line.to_string(),
    }
}

/// "now", "5m", "3h", "2d".
pub fn relative_age(modified: SystemTime) -> String {
    let seconds = modified.elapsed().map_or(0, |elapsed| elapsed.as_secs());
    match seconds {
        0..60 => t!("age-now"),
        60..3_600 => t!("age-minutes", count = seconds / 60),
        3_600..86_400 => t!("age-hours", count = seconds / 3_600),
        _ => t!("age-days", count = seconds / 86_400),
    }
}

/// `/Users/me/project` → `~/project`.
pub fn display_path(path: &Path) -> String {
    match home_directory() {
        Some(home) => match path.strip_prefix(&home) {
            Ok(relative_path) => format!("~/{}", relative_path.display()),
            Err(_) => path.display().to_string(),
        },
        None => path.display().to_string(),
    }
}

pub fn home_directory() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let variable = "USERPROFILE";
    #[cfg(not(target_os = "windows"))]
    let variable = "HOME";
    std::env::var_os(variable).map(PathBuf::from)
}

/// The app's own files (settings, projects, plugins): `~/Library/Application
/// Support/pi-gpui` on macOS, `$XDG_CONFIG_HOME/pi-gpui` (`~/.config/pi-gpui`)
/// elsewhere.
pub fn app_data_directory() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some(home_directory()?.join("Library/Application Support/pi-gpui"));
    }
    if cfg!(target_os = "windows") {
        return std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .map(|path| path.join("pi-gpui"))
            .or_else(|| Some(home_directory()?.join("AppData/Roaming/pi-gpui")));
    }
    Some(xdg_directory("XDG_CONFIG_HOME", ".config")?.join("pi-gpui"))
}

/// Downloads that can be thrown away: `~/Library/Caches/pi-gpui` on macOS,
/// `$XDG_CACHE_HOME/pi-gpui` (`~/.cache/pi-gpui`) elsewhere.
pub fn app_cache_directory() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some(home_directory()?.join("Library/Caches/pi-gpui"));
    }
    if cfg!(target_os = "windows") {
        return std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .map(|path| path.join("pi-gpui/cache"))
            .or_else(|| Some(home_directory()?.join("AppData/Local/pi-gpui/cache")));
    }
    Some(xdg_directory("XDG_CACHE_HOME", ".cache")?.join("pi-gpui"))
}

/// An XDG base directory; relative values are ignored, as the spec says.
fn xdg_directory(variable: &str, fallback: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(home_directory()?.join(fallback)))
}

pub(crate) fn same_directory(cwd: &str, workspace: &Path) -> bool {
    let cwd = Path::new(cwd);
    cwd == workspace || crate::platform::canonical(cwd).is_ok_and(|cwd| cwd == workspace)
}

pub(crate) fn trim_line(line: &[u8]) -> &[u8] {
    let mut end = line.len();
    while end > 0 && matches!(line[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    &line[..end]
}

pub(crate) fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn skill_blocks_come_off_a_sent_message() {
        let block = |name: &str| {
            format!(
                "<skill name=\"{name}\" location=\"/s/{name}/SKILL.md\">\nReferences are relative to /s/{name}.\n\nDo it.\n</skill>"
            )
        };
        // pi's form: the instructions, then the request.
        let stored = format!("{}\n\nfix the tests", block("commit"));
        assert_eq!(
            split_skill_blocks(&stored),
            (vec!["commit"], "fix the tests")
        );
        assert_eq!(typed_text(&stored), "/skill:commit fix the tests");
        // The app's form keeps the names in the message.
        let stored = format!(
            "{}\n\n{}\n\nfix it, then /skill:commit like /skill:plain",
            block("commit"),
            block("plain")
        );
        assert_eq!(split_skill_blocks(&stored).0, ["commit", "plain"]);
        assert_eq!(
            typed_text(&stored),
            "fix it, then /skill:commit like /skill:plain"
        );
        // A skill alone, and text without skills.
        assert_eq!(typed_text(&block("commit")), "/skill:commit");
        assert_eq!(
            split_skill_blocks("plain <skill> text"),
            (vec![], "plain <skill> text")
        );
        assert_eq!(typed_text("plain"), "plain");
    }

    #[test]
    fn workspace_encoding_matches_pi() {
        assert_eq!(
            encode_workspace(Path::new("/Users/me/projects/pi-gpui")),
            "--Users-me-projects-pi-gpui--"
        );
        // Windows, with the path as `platform::canonical` gives it.
        assert_eq!(
            encode_workspace(Path::new(r"C:\Users\JC")),
            "--C--Users-JC--"
        );
    }

    #[test]
    fn title_prefers_latest_session_name() {
        let directory = std::env::temp_dir().join(format!("pi-gpui-test-{}", std::process::id()));
        fs::create_dir_all(&directory).expect("temp dir");
        let workspace = crate::platform::canonical(&directory).expect("canonical");
        let session = workspace.join("session.jsonl");
        let mut file = File::create(&session).expect("session file");
        // serde_json escapes the backslashes Windows paths contain.
        let header = serde_json::json!({
            "type": "session",
            "version": 3,
            "id": "x",
            "cwd": workspace.to_string_lossy(),
        });
        writeln!(file, "{header}").expect("write");
        writeln!(file, r#"{{"type":"message","id":"a","message":{{"role":"user","content":"  \nFirst question\nsecond line"}}}}"#).expect("write");
        drop(file);
        assert_eq!(
            read_title(&session, &workspace).as_deref(),
            Some("First question")
        );

        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(&session)
            .expect("append");
        writeln!(
            file,
            r#"{{"type":"session_info","id":"b","name":"Refactoring"}}"#
        )
        .expect("write");
        drop(file);
        assert_eq!(
            read_title(&session, &workspace).as_deref(),
            Some("Refactoring")
        );

        assert_eq!(read_title(&session, Path::new("/elsewhere")), None);
        fs::remove_dir_all(&directory).ok();
    }

}
