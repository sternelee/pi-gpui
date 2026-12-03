//! The session catalog the GUI's sidebar needs, read straight from octet's
//! store. Octet owns the writer (`octet_agent::Session`); this reads the
//! documented envelope and ignores records it does not use.
//!
//! Layout: `${OCTET_SESSION_DIR:-~/.octet/sessions}/<workspace-key>/<timestamp>-<suffix>.jsonl`,
//! with the workspace key being FNV-1a over the workspace path in 12 hex digits
//! (`workspace_key` in octet's `session_store.rs`).

use std::path::{Path, PathBuf};

use serde_json::Value;

/// One row of the sidebar's session list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    pub path: PathBuf,
    /// The first user message, trimmed to one line.
    pub title: String,
    /// Newest entry time octet recorded.
    pub updated_unix_ms: Option<u64>,
    /// Messages on the stored graph, not just the active branch.
    pub entries: usize,
}

/// Where octet keeps sessions: `OCTET_SESSION_DIR`, else `~/.octet/sessions`.
pub fn root() -> PathBuf {
    if let Some(directory) = std::env::var_os("OCTET_SESSION_DIR") {
        return PathBuf::from(directory);
    }
    let home = std::env::var_os("HOME").unwrap_or_default();
    PathBuf::from(home).join(".octet").join("sessions")
}

/// The directory holding one workspace's sessions.
pub fn workspace_dir(workspace: &Path) -> PathBuf {
    root().join(workspace_key(workspace))
}

/// octet's workspace key: FNV-1a over the path, zero-padded to 12 hex digits.
pub fn workspace_key(workspace: &Path) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in workspace.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:012x}")
}

/// Every session of `workspace`, newest first. A file that cannot be read is
/// skipped: one broken transcript must not empty the sidebar.
pub fn list(workspace: &Path) -> Vec<SessionSummary> {
    let directory = workspace_dir(workspace);
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut sessions: Vec<SessionSummary> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .filter_map(|path| summary(&path))
        .collect();
    sessions.sort_by_key(|session| std::cmp::Reverse(session.updated_unix_ms.unwrap_or(0)));
    sessions
}

/// Reads one session file. Only the fields the sidebar shows are used.
///
/// A file with no entries yet is `None`: octet creates the session file before
/// the first message is appended, and a row with a timestamp for a title is
/// noise in the sidebar.
pub fn summary(path: &Path) -> Option<SessionSummary> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut entries = 0;
    let mut updated = None;
    let mut title = None;
    for line in text.lines() {
        // A torn final line is expected after a crash; octet drops it too.
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let timestamp = record
            .get("timestamp_unix_ms")
            .and_then(Value::as_u64)
            .or_else(|| record.get("created_unix_ms").and_then(Value::as_u64));
        if let Some(timestamp) = timestamp {
            updated = Some(updated.map_or(timestamp, |current: u64| current.max(timestamp)));
        }
        if record.get("type").and_then(Value::as_str) != Some("entry") {
            continue;
        }
        let Some(value) = record.get("value") else {
            continue;
        };
        if value.get("type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        entries += 1;
        if title.is_none() {
            title = user_text(value);
        }
    }
    // Only messages count: a header alone is a session octet has not used.
    if entries == 0 {
        return None;
    }
    let title = title.unwrap_or_else(|| "Untitled session".to_string());
    Some(SessionSummary {
        path: path.to_path_buf(),
        title,
        updated_unix_ms: updated,
        entries,
    })
}

/// The text of a user message: `{"type":"message","User":{"content":[{"Text":"…"}]}}`.
fn user_text(value: &Value) -> Option<String> {
    let content = value.get("User")?.get("content")?.as_array()?;
    let parts: Vec<&str> = content
        .iter()
        .filter_map(|part| part.get("Text").and_then(Value::as_str))
        .collect();
    if parts.is_empty() {
        return None;
    }
    let line = parts
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed: String = line.chars().take(80).collect();
    Some(if trimmed.is_empty() {
        "Untitled session".to_string()
    } else {
        trimmed
    })
}

/// Whether `file` lives in octet's store, i.e. the session is octet's to
/// delete and not pi's.
pub fn owns(file: &Path) -> bool {
    let Ok(root) = root().canonicalize() else {
        return false;
    };
    let Ok(file) = file.canonicalize() else {
        return false;
    };
    file.starts_with(root)
}

/// Moves a session to the store's `.trash/`, where octet's own delete puts it.
pub fn trash(path: &Path) -> std::io::Result<PathBuf> {
    let directory = path
        .parent()
        .ok_or_else(|| std::io::Error::other("a session outside a directory"))?;
    let trash = directory.join(".trash");
    std::fs::create_dir_all(&trash)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "session.jsonl".to_string());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|age| age.as_millis())
        .unwrap_or_default();
    let destination = trash.join(format!("{stamp}-{name}"));
    std::fs::rename(path, &destination)?;
    Ok(destination)
}


/// The workspace a session file belongs to.
///
/// octet names a workspace's folder by a hash of its path and records nothing
/// inside the files, so a file alone cannot name its project. `known` is the
/// list to try: the first project whose key matches the file's folder wins.
pub fn workspace_of(path: &Path, known: &[PathBuf]) -> Option<PathBuf> {
    let folder = path.parent()?.file_name()?.to_string_lossy().into_owned();
    known
        .iter()
        .find(|workspace| workspace_key(workspace) == folder)
        .cloned()
}

/// The workspace folders octet holds sessions for, named by hashing the
/// projects the app knows. A folder whose project is not in `known` is left
/// out: its hash cannot be reversed.
pub fn workspaces_among(known: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    let root = root();
    known
        .iter()
        .map(|workspace| (workspace.clone(), workspace_dir(workspace)))
        .filter(|(_, directory)| directory.is_dir())
        .filter(|(_, directory)| directory != &root)
        .collect()
}

/// Every session in one workspace directory, newest first. The directory name
/// is octet's workspace key, so the path comes from the files themselves.
pub fn list_in(directory: &Path) -> Vec<SessionSummary> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut sessions: Vec<SessionSummary> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .filter_map(|path| summary(&path))
        .collect();
    sessions.sort_by_key(|session| std::cmp::Reverse(session.updated_unix_ms.unwrap_or(0)));
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_keys_match_octets() {
        // Computed with the same FNV-1a loop in another language, so this is not
        // a test of our own arithmetic against itself.
        assert_eq!(
            workspace_key(Path::new("/Users/x/project")),
            "dcb80cbc3bcf03f3"
        );
        assert_eq!(workspace_key(Path::new("/")), "af63a24c860189fe");
        assert_eq!(workspace_key(Path::new("/tmp/uicheck/project")).len(), 16);
    }

    #[test]
    fn lists_a_session_by_its_first_user_message() {
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-octet-catalog-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("2026-11-27T10-00-00-000Z_abc.jsonl");
        std::fs::write(
            &path,
            concat!(
                r#"{"type":"header","workspace":"/x","created_unix_ms":100}"#,
                "\n",
                r#"{"type":"entry","id":"e1","parent":null,"timestamp_unix_ms":110,"value":{"type":"message","User":{"content":[{"Text":"Fix the parser\nplease"}]}}}"#,
                "\n",
                r#"{"type":"entry","id":"e2","parent":"e1","timestamp_unix_ms":120,"value":{"type":"message","Assistant":{"content":[],"model":"m","protocol":"openai_chat"}}}"#,
                "\n",
                r#"{"type":"usage","cost_microdollars":5}"#,
                "\n",
                // A torn last line, as after a crash.
                r#"{"type":"entry","id":"e3""#,
            ),
        )
        .unwrap();

        let summary = summary(&path).expect("a readable session");
        assert_eq!(summary.title, "Fix the parser please");
        assert_eq!(summary.entries, 2);
        assert_eq!(summary.updated_unix_ms, Some(120));

        let moved = trash(&path).unwrap();
        assert!(!path.exists());
        assert!(moved.starts_with(directory.join(".trash")));
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_session_octet_created_but_never_used_is_not_a_row() {
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-octet-empty-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let empty = directory.join("1-empty.jsonl");
        // octet creates the file, then the header, before any message.
        std::fs::write(&empty, "").unwrap();
        assert!(summary(&empty).is_none());
        std::fs::write(
            &empty,
            r#"{"type":"header","header":{"id":"x","cwd":"/x","timestamp_unix_ms":10}}"#,
        )
        .unwrap();
        assert!(summary(&empty).is_none());
        std::fs::remove_dir_all(&directory).ok();
    }
}
