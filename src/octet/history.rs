//! A stored session, read through octet's own `Session` instead of parsing its
//! JSONL. The transcript and the session tree both come from here.
//!
//! Octet owns the file format and the parent links; `Session::open_read_only`
//! replays them into `Entry`s without repairing or appending anything, so
//! showing a session never touches its bytes. Nothing in this module decides
//! what the model sees: that is `Session::context`, which folds compaction in.
//! The transcript wants the opposite — every message on the active branch — so
//! the branch is walked here from the head.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use octet_agent::{Entry, EntryValue, Session};
use octet_ai::{AssistantPart, Message, ToolResultPart, UserPart};

/// What a message part is, in the terms the transcript draws.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Reasoning(String),
    /// A call the assistant asked for; `args` is the decoded argument object.
    ToolCall {
        id: String,
        name: String,
        args: serde_json::Value,
    },
    /// The outcome of an earlier call, carried on a user message.
    ToolResult {
        id: String,
        name: Option<String>,
        text: String,
        is_error: bool,
    },
    /// An image or other media part, which the transcript shows as a chip.
    Media,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

/// One entry of the session graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry_ {
    pub id: String,
    pub parent: Option<String>,
    pub at_unix_ms: Option<u64>,
    pub value: Value_,
}

/// The payloads the transcript and the tree care about. Everything else is a
/// marker (a model change, a skill activation) and stays out of both.
#[derive(Clone, Debug, PartialEq)]
pub enum Value_ {
    Message {
        role: Role,
        parts: Vec<Part>,
        /// The model that produced an assistant message, for the row header.
        model: Option<String>,
    },
    Compaction {
        summary: String,
    },
    BranchSummary {
        summary: String,
    },
    /// An entry neither surface shows; it is still a parent for its children.
    Marker,
}

impl Entry_ {
    /// The text a tree row shows for this entry, or `None` when it is folded
    /// away (a tool call, a marker, an empty answer).
    pub fn tree_text(&self) -> Option<String> {
        match &self.value {
            Value_::Message { role, parts, .. } => {
                let body: Vec<&str> = parts
                    .iter()
                    .filter_map(|part| match part {
                        Part::Text(text) => Some(text.as_str()),
                        // The tool's own row says what happened.
                        Part::ToolCall { .. } | Part::ToolResult { .. } => None,
                        Part::Reasoning(_) => None,
                        Part::Media => Some("[image]"),
                    })
                    .filter(|text| !text.trim().is_empty())
                    .collect();
                if body.is_empty() {
                    return None;
                }
                let text = body.join("\n\n");
                Some(match role {
                    Role::User => text,
                    Role::Assistant => format!("Assistant: {text}"),
                })
            }
            Value_::Compaction { .. } => Some("Compaction".to_string()),
            Value_::BranchSummary { .. } => Some("Branch summary".to_string()),
            Value_::Marker => None,
        }
    }

    /// Whether the tree shows a row for this entry at all.
    #[cfg(test)]
    pub fn visible(&self) -> bool {
        self.tree_text().is_some()
    }
}

/// A whole session: every branch, the labels octet stores beside them, and the
/// head the file currently points at.
#[derive(Clone, Debug, Default)]
pub struct SessionView {
    pub entries: Vec<Entry_>,
    pub labels: BTreeMap<String, String>,
    pub head: Option<String>,
}

impl SessionView {
    /// The entries from the root to the head, oldest first: what the transcript
    /// shows. A broken parent link ends the walk instead of looping.
    pub fn active_branch(&self) -> Vec<&Entry_> {
        let index: HashMap<&str, &Entry_> = self
            .entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry))
            .collect();
        let mut chain = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut cursor = self.head.as_deref();
        while let Some(id) = cursor {
            if !seen.insert(id) {
                break;
            }
            let Some(entry) = index.get(id) else { break };
            chain.push(*entry);
            cursor = entry.parent.as_deref();
        }
        chain.reverse();
        chain
    }
}

/// Reads a stored session. A file octet would refuse (corrupt, or written by a
/// newer octet) comes back as an error for the transcript to show.
pub fn read(path: &Path) -> Result<SessionView, String> {
    let session = Session::open_read_only(path)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?;
    Ok(view(&session))
}

fn view(session: &Session) -> SessionView {
    SessionView {
        entries: session.entries().iter().map(entry).collect(),
        labels: session
            .entry_labels()
            .iter()
            .map(|(id, label)| (id.0.clone(), label.clone()))
            .collect(),
        head: session.head().map(|id| id.0),
    }
}

fn entry(entry: &Entry) -> Entry_ {
    Entry_ {
        id: entry.id.0.clone(),
        parent: entry.parent.as_ref().map(|parent| parent.0.clone()),
        at_unix_ms: entry.timestamp_unix_ms,
        value: value(&entry.value),
    }
}

fn value(value: &EntryValue) -> Value_ {
    match value {
        EntryValue::Message(message) => message_value(message),
        EntryValue::Compaction { summary, .. } => Value_::Compaction {
            summary: summary.clone(),
        },
        EntryValue::BranchSummary { summary, .. } => Value_::BranchSummary {
            summary: summary.clone(),
        },
        // Every remaining variant is bookkeeping: replay sidecars, config
        // markers, skill snapshots. The transcript shows none of them, but
        // their children still hang off them.
        _ => Value_::Marker,
    }
}

fn message_value(message: &Message) -> Value_ {
    match message {
        Message::User(user) => Value_::Message {
            role: Role::User,
            model: None,
            parts: user.content.iter().map(user_part).collect(),
        },
        Message::Assistant(assistant) => Value_::Message {
            role: Role::Assistant,
            model: Some(assistant.model.0.clone()),
            parts: assistant
                .content
                .iter()
                .filter_map(assistant_part)
                .collect(),
        },
    }
}

fn user_part(part: &UserPart) -> Part {
    match part {
        UserPart::Text(text) => Part::Text(text.clone()),
        UserPart::Media(_) => Part::Media,
        UserPart::ToolResult(result) => {
            let text = result
                .content
                .iter()
                .map(|part| match part {
                    ToolResultPart::Text(text) => text.clone(),
                    ToolResultPart::Media(_) => "[image]".to_string(),
                })
                .collect::<Vec<_>>()
                .join("\n");
            Part::ToolResult {
                id: result.tool_call_id.0.clone(),
                name: result.tool_name.clone(),
                text,
                is_error: result.is_error,
            }
        }
    }
}

/// Opaque provider metadata has no display form; it is dropped rather than
/// turned into an empty part.
fn assistant_part(part: &AssistantPart) -> Option<Part> {
    match part {
        AssistantPart::Text(text) => Some(Part::Text(text.clone())),
        AssistantPart::Reasoning(reasoning) => reasoning
            .text
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .map(|text| Part::Reasoning(text.to_string())),
        AssistantPart::ToolCall(call) => Some(Part::ToolCall {
            id: call.id.0.clone(),
            name: call.name.clone(),
            args: call.arguments_value().unwrap_or(serde_json::Value::Null),
        }),
        AssistantPart::Media(_) => Some(Part::Media),
        AssistantPart::ProviderMetadata(_) => None,
    }
}

/// What the context ring and the usage panel show, from octet's own records.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    /// Tokens the next request would send, as octet estimates it.
    pub context_tokens: Option<u64>,
    pub context_window: Option<u64>,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Cumulative session cost, in microdollars.
    pub cost_microdollars: Option<u64>,
}

/// Sums the usage records octet kept for this session and asks the store how
/// big the next request would be.
///
/// The context figure comes from `Session::context`, i.e. the active branch
/// after compaction, which is what the model would actually see; the token
/// totals come from the usage records, one per provider call.
pub fn usage(path: &Path) -> Result<Totals, String> {
    let session = Session::open_read_only(path)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?;
    Ok(usage_of(&session))
}

fn usage_of(session: &Session) -> Totals {
    let mut usage = Totals::default();
    for record in session.usage_records() {
        usage.input += record.usage.input_tokens;
        usage.output += record.usage.output_tokens;
        usage.cache_read += record.usage.cache_read_tokens;
        usage.cache_write += record.usage.cache_write_tokens;
    }
    // The store keeps the running total in its own carry, so the last record's
    // figure is not the session total.
    let total = session.total_cost_microdollars();
    usage.cost_microdollars = (total > 0).then_some(total);
    usage
}

/// Reads the session's usage, plus the context size and window from an agent
/// that already knows its model. The two come from different places: the
/// totals are durable records, the context estimate depends on the running
/// model's window, which the store alone does not know.
pub fn usage_with_context(
    session: &Session,
    breakdown: Option<&octet_agent::ContextBreakdown>,
) -> Totals {
    let mut usage = usage_of(session);
    if let Some(breakdown) = breakdown {
        usage.context_tokens = Some(breakdown.total_tokens);
        usage.context_window = Some(breakdown.context_limit);
    }
    usage
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape octet writes, as the store's own tests build it.
    fn session_file(directory: &Path) -> std::path::PathBuf {
        std::fs::create_dir_all(directory).unwrap();
        std::path::PathBuf::from(directory).join("s.jsonl")
    }

    fn write(path: &Path, lines: &[&str]) {
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
    }

    #[test]
    fn the_active_branch_walks_from_the_head() {
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-octet-history-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let path = session_file(&directory);
        write(
            &path,
            &[
                r#"{"type":"entry","id":"001","parent":null,"timestamp_unix_ms":10,"value":{"type":"message","User":{"content":[{"Text":"first ask"}]}}}"#,
                r#"{"type":"head","id":"001","total_cost_microdollars":0}"#,
                r#"{"type":"entry","id":"002","parent":"001","timestamp_unix_ms":20,"value":{"type":"message","Assistant":{"content":[{"Text":"first answer"}],"model":"gpt-4o-mini","protocol":"open_ai_chat"}}}"#,
                r#"{"type":"head","id":"002","total_cost_microdollars":0}"#,
                // A second branch from 001, and the head moves to it.
                r#"{"type":"entry","id":"003","parent":"001","timestamp_unix_ms":30,"value":{"type":"message","User":{"content":[{"Text":"other branch"}]}}}"#,
                r#"{"type":"head","id":"003","total_cost_microdollars":0}"#,
            ],
        );
        let view = read(&path).expect("a readable session");
        assert_eq!(view.entries.len(), 3);
        assert_eq!(view.head.as_deref(), Some("003"));
        let branch: Vec<&str> = view
            .active_branch()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        assert_eq!(branch, ["001", "003"]);
        assert_eq!(
            view.entries[1].tree_text().as_deref(),
            Some("Assistant: first answer")
        );
        assert_eq!(view.entries[0].tree_text().as_deref(), Some("first ask"));
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn tool_calls_and_results_are_parts_not_tree_rows() {
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-octet-history-tools-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let path = session_file(&directory);
        write(
            &path,
            &[
                r#"{"type":"entry","id":"001","parent":null,"value":{"type":"message","User":{"content":[{"Text":"list files"}]}}}"#,
                r#"{"type":"entry","id":"002","parent":"001","value":{"type":"message","Assistant":{"content":[{"ToolCall":{"async":false,"id":"c1","name":"bash","arguments_json":"{\"command\":\"ls\"}"}}],"model":"m","protocol":"open_ai_chat"}}}"#,
                r#"{"type":"entry","id":"003","parent":"002","value":{"type":"message","User":{"content":[{"ToolResult":{"tool_call_id":"c1","content":[{"Text":"a.rs"}],"is_error":false,"tool_name":"bash"}}]}}}"#,
                r#"{"type":"head","id":"003","total_cost_microdollars":0}"#,
            ],
        );
        let view = read(&path).expect("a readable session");
        // An assistant turn that only called a tool has no tree row...
        assert!(!view.entries[1].visible());
        // ...but its call is a part the transcript turns into a tool row.
        match &view.entries[1].value {
            Value_::Message { parts, .. } => match &parts[0] {
                Part::ToolCall { id, name, args } => {
                    assert_eq!(id, "c1");
                    assert_eq!(name, "bash");
                    assert_eq!(args["command"], "ls");
                }
                other => panic!("expected a tool call, got {other:?}"),
            },
            other => panic!("expected a message, got {other:?}"),
        }
        match &view.entries[2].value {
            Value_::Message { parts, .. } => match &parts[0] {
                Part::ToolResult { id, text, is_error, .. } => {
                    assert_eq!(id, "c1");
                    assert_eq!(text, "a.rs");
                    assert!(!is_error);
                }
                other => panic!("expected a tool result, got {other:?}"),
            },
            other => panic!("expected a message, got {other:?}"),
        }
        // The tool result is not a row of its own either.
        assert!(!view.entries[2].visible());
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn a_missing_file_is_an_error_not_an_empty_session() {
        let path = std::env::temp_dir().join("pi-gpui-octet-history-never-written.jsonl");
        assert!(read(&path).is_err());
    }
}
