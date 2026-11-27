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
    let title = title.unwrap_or_else(|| {
        path.file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled session".to_string())
    });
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

/// Moves a session to the store's `.trash/`, where octet's own delete puts it.
#[allow(dead_code, reason = "the sidebar's delete uses it once it is wired")]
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
}

/// One entry of a session's graph, for the tree overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    pub id: String,
    pub parent: Option<String>,
    pub at_unix_ms: Option<u64>,
    /// What the row says: the message text, or what the entry is.
    pub label: String,
    /// The active head of the stored session.
    pub head: bool,
}

/// Every entry of a session with its parent, oldest first.
///
/// Reads the same JSONL as [`list`]: octet owns the writer, this only needs the
/// graph the tree walks. `head` comes from the file's last `head` record.
pub fn tree(path: &Path) -> Vec<TreeEntry> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut entries: Vec<TreeEntry> = Vec::new();
    let mut head: Option<String> = None;
    for line in text.lines() {
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match record.get("type").and_then(Value::as_str) {
            Some("head") => head = record.get("id").and_then(Value::as_str).map(str::to_string),
            Some("entry") => {
                let Some(id) = record.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let value = record.get("value");
                entries.push(TreeEntry {
                    id: id.to_string(),
                    parent: record
                        .get("parent")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    at_unix_ms: record.get("timestamp_unix_ms").and_then(Value::as_u64),
                    label: label_of(value),
                    head: false,
                });
            }
            _ => {}
        }
    }
    if let Some(head) = head {
        for entry in &mut entries {
            entry.head = entry.id == head;
        }
    }
    entries
}

/// A tree row's text: the message body, or the kind of entry it is.
fn label_of(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "Entry".to_string();
    };
    match value.get("type").and_then(Value::as_str) {
        Some("message") => {
            for role in ["User", "Assistant"] {
                let Some(content) = value.get(role).and_then(|m| m.get("content")) else {
                    continue;
                };
                let text: String = content
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|part| part.get("Text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(" ");
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if !text.is_empty() {
                    let trimmed: String = text.chars().take(100).collect();
                    return if role == "User" {
                        trimmed
                    } else {
                        format!("Assistant: {trimmed}")
                    };
                }
            }
            "Message".to_string()
        }
        Some("compaction") => "Compaction".to_string(),
        Some("branch_summary") => "Branch summary".to_string(),
        Some(other) => other.replace('_', " "),
        None => "Entry".to_string(),
    }
}

#[cfg(test)]
mod tree_tests {
    use super::*;

    #[test]
    fn the_tree_keeps_parents_and_marks_the_head() {
        let directory =
            std::env::temp_dir().join(format!("pi-gpui-octet-tree-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("session.jsonl");
        std::fs::write(
            &path,
            concat!(
                r#"{"type":"entry","id":"e1","parent":null,"timestamp_unix_ms":1,"value":{"type":"message","User":{"content":[{"Text":"first ask"}]}}}"#,
                "\n",
                r#"{"type":"entry","id":"e2","parent":"e1","timestamp_unix_ms":2,"value":{"type":"message","Assistant":{"content":[{"Text":"first answer"}],"model":"m","protocol":"openai_chat"}}}"#,
                "\n",
                r#"{"type":"entry","id":"e3","parent":"e1","timestamp_unix_ms":3,"value":{"type":"message","User":{"content":[{"Text":"other branch"}]}}}"#,
                "\n",
                r#"{"type":"entry","id":"e4","parent":"e2","timestamp_unix_ms":4,"value":{"type":"compaction","summary":"so far","first_kept":"e1","active_skills":[],"skill_resources":[]}}"#,
                "\n",
                r#"{"type":"head","id":"e4"}"#,
                "\n",
            ),
        )
        .unwrap();
        let entries = tree(&path);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].parent, None);
        assert_eq!(entries[1].parent.as_deref(), Some("e1"));
        assert_eq!(entries[2].parent.as_deref(), Some("e1"));
        assert_eq!(entries[2].label, "other branch");
        assert!(entries[1].label.starts_with("Assistant:"));
        assert_eq!(entries[3].label, "Compaction");
        assert!(entries[3].head);
        assert!(!entries[0].head);
        std::fs::remove_dir_all(&directory).ok();
    }
}
