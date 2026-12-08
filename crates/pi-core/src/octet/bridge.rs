//! octet's events as the records this transcript already draws.
//!
//! `chat.rs` builds its rows from pi's JSONL records; the octet backend feeds
//! the same `apply_batch` path so the row model, list bookkeeping, markdown,
//! tool rows and cancellation stay in one place while the backend is ported.
//! The record shapes below are pi's, not ours.

use serde_json::{Value, json};

use super::{Channel, OctetEvent};

/// Turns octet events into pi records, keeping the "is an assistant message
/// open" state that pi's own stream carried.
#[derive(Default)]
pub struct Bridge {
    assistant_open: bool,
}

impl Bridge {
    pub fn records(&mut self, event: &OctetEvent) -> Vec<Value> {
        match event {
            OctetEvent::Delta { channel, text } => {
                let mut records = self.open_assistant();
                let kind = match channel {
                    Channel::Text => "text_delta",
                    Channel::Reasoning => "thinking_delta",
                };
                records.push(json!({
                    "type": "message_update",
                    "assistantMessageEvent": { "type": kind, "delta": text },
                }));
                records
            }
            OctetEvent::ToolStarted { id, name, args } => {
                let mut records = self.open_assistant();
                records.push(json!({
                    "type": "tool_execution_start",
                    "toolCallId": id,
                    "toolName": name,
                    "args": args,
                }));
                records
            }
            OctetEvent::ToolFinished {
                id,
                text,
                is_error,
                duration_ms,
            } => vec![json!({
                "type": "tool_execution_end",
                "toolCallId": id,
                "result": { "content": [{ "type": "text", "text": text }] },
                "isError": is_error,
                "durationMs": duration_ms,
            })],
            // The reply is complete: the next delta belongs to a new assistant
            // row, so a steering message and what follows it stay in order.
            OctetEvent::TurnFinished => {
                self.assistant_open = false;
                Vec::new()
            }
            // Approvals are a card the UI adds, not a transcript row.
            OctetEvent::Approval(_) => Vec::new(),
            // The tree moved: the UI reloads the transcript from the store. A
            // pi record would only echo it back to a process that is not there.
            OctetEvent::TreeMoved { .. } => Vec::new(),
            // The compaction record is in the store already: the UI reloads
            // the branch from it and shows the summary as a row there.
            OctetEvent::Compacted => Vec::new(),
            // The ring and the panel are the UI's own, not transcript rows.
            OctetEvent::Usage(_) => Vec::new(),
            // The picker shows the level; the transcript says nothing.
            OctetEvent::Reasoning(_) => Vec::new(),
            // The chips show the model; the transcript says nothing.
            OctetEvent::Model { .. } => Vec::new(),
            // The UI opens the new file; nothing belongs in this transcript.
            OctetEvent::Forked { .. } => Vec::new(),
            // The tool row and the approval card already say what happened; a
            // separate notice would repeat them.
            OctetEvent::Denied { .. } => Vec::new(),
            OctetEvent::Settled { aborted } => {
                self.assistant_open = false;
                vec![json!({ "type": "agent_settled", "aborted": aborted })]
            }
            OctetEvent::Failed(error) => {
                self.assistant_open = false;
                vec![
                    json!({ "type": "octet_error", "message": error }),
                    json!({ "type": "agent_settled", "aborted": false }),
                ]
            }
        }
    }

    /// pi starts a message before its first delta; a row per octet turn.
    fn open_assistant(&mut self) -> Vec<Value> {
        if self.assistant_open {
            return Vec::new();
        }
        self.assistant_open = true;
        vec![json!({
            "type": "message_start",
            "message": { "role": "assistant", "timestamp": now_ms() },
        })]
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|age| age.as_millis() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(records: &[Value]) -> Vec<&str> {
        records
            .iter()
            .map(|record| record["type"].as_str().unwrap_or_default())
            .collect()
    }

    #[test]
    fn one_assistant_row_per_turn() {
        let mut bridge = Bridge::default();
        assert_eq!(
            kinds(&bridge.records(&OctetEvent::Delta {
                channel: Channel::Text,
                text: "hi".into()
            })),
            ["message_start", "message_update"]
        );
        assert_eq!(
            kinds(&bridge.records(&OctetEvent::ToolStarted {
                id: "t1".into(),
                name: "bash".into(),
                args: json!({ "command": "ls" }),
            })),
            ["tool_execution_start"]
        );
        assert_eq!(
            kinds(&bridge.records(&OctetEvent::ToolFinished {
                id: "t1".into(),
                text: "ok".into(),
                is_error: false,
                duration_ms: 3,
            })),
            ["tool_execution_end"]
        );
        assert_eq!(
            kinds(&bridge.records(&OctetEvent::Settled { aborted: false })),
            ["agent_settled"]
        );
        // The next turn opens a new assistant message.
        assert_eq!(
            kinds(&bridge.records(&OctetEvent::Delta {
                channel: Channel::Reasoning,
                text: "think".into()
            })),
            ["message_start", "message_update"]
        );
    }

    #[test]
    fn a_tool_call_without_text_still_opens_its_message() {
        let mut bridge = Bridge::default();
        assert_eq!(
            kinds(&bridge.records(&OctetEvent::ToolStarted {
                id: "t1".into(),
                name: "read".into(),
                args: json!({ "path": "README.md" }),
            })),
            ["message_start", "tool_execution_start"]
        );
    }
}
