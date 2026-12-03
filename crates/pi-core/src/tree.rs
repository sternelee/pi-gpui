//! The session tree from RPC `get_entries`, flattened into lines for the tree
//! view. `get_tree` is not used: it nests one level per entry, which a long
//! session pushes past serde_json's recursion limit.
//!
//! Only entries a person cares about become lines: user messages, assistant
//! answers with text, compactions and branch summaries. Tool calls, tool
//! results, model changes and other bookkeeping are folded away; their
//! children attach to the nearest visible ancestor.
//!
//! A linear stretch of conversation stays at one indentation level; only a
//! branch point indents, drawn with `├`/`└` connectors. Of the branches at a
//! point, the one holding the current position comes last, so the active
//! conversation reads straight down to the end of the list.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    User,
    Assistant,
    Compaction,
    BranchSummary,
}

/// One column of the drawing to the left of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gutter {
    /// A branch above continues below this line.
    Pipe,
    Blank,
    /// This line starts a branch that has siblings below it.
    Tee,
    /// This line starts the last branch at its point.
    Corner,
}

#[derive(Clone, Debug)]
pub struct TreeLine {
    pub id: String,
    /// The entry this one follows, for a backend whose fork cuts after an
    /// entry rather than before the next one.
    pub parent: Option<String>,
    pub kind: NodeKind,
    /// Full text, for the preview and for editing a user message again.
    pub text: String,
    pub gutter: Vec<Gutter>,
    /// On the path from the root to the current position.
    pub active: bool,
    /// The current position (the last visible entry of the active path).
    pub current: bool,
    pub label: Option<String>,
}

struct Visible {
    id: String,
    /// The entry this one follows, when the backend can fork at a parent.
    parent: Option<String>,
    kind: NodeKind,
    text: String,
    label: Option<String>,
    active: bool,
    /// Indices into the node list, in append order.
    children: Vec<usize>,
}

/// Flattens a `get_entries` response. Returns the lines and the index of the
/// current position.
pub fn flatten(data: &Value) -> (Vec<TreeLine>, Option<usize>) {
    let entries = data["entries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();

    let mut parents: HashMap<&str, Option<&str>> = HashMap::new();
    let mut labels: HashMap<&str, &str> = HashMap::new();
    for entry in entries {
        let Some(id) = entry["id"].as_str() else {
            continue;
        };
        let parent = entry["parentId"].as_str().filter(|parent| *parent != id);
        parents.insert(id, parent);
        if entry["type"] == "label"
            && let Some(target) = entry["targetId"].as_str()
        {
            match entry["label"].as_str().filter(|label| !label.is_empty()) {
                Some(label) => labels.insert(target, label),
                None => labels.remove(target),
            };
        }
    }

    // The path from the leaf to the root. Bounded in case of a parent cycle.
    let mut active = HashSet::new();
    let mut cursor = data["leafId"].as_str();
    while let Some(id) = cursor {
        if !active.insert(id) {
            break;
        }
        cursor = parents.get(id).copied().flatten();
    }

    let mut visible = Vec::new();
    for entry in entries {
        let Some(id) = entry["id"].as_str() else {
            continue;
        };
        let Some((kind, text)) = describe(entry) else {
            continue;
        };
        visible.push(Node {
            id: id.to_string(),
            parent: parents.get(id).copied().flatten().map(str::to_string),
            kind,
            text,
            label: labels.get(id).map(|label| label.to_string()),
            active: active.contains(id),
        });
    }
    let parents: HashMap<String, Option<String>> = parents
        .into_iter()
        .map(|(id, parent)| (id.to_string(), parent.map(str::to_string)))
        .collect();
    layout(visible, &parents)
}

/// Flattens a stored octet session. The tree's own view of it, without the
/// session: ids, parents, what each row says, and which path leads to the head.
pub fn from_session(
    entries: &[crate::octet::history::Entry_],
    labels: &std::collections::BTreeMap<String, String>,
    head: Option<&str>,
) -> (Vec<TreeLine>, Option<usize>) {
    // The path from the head to the root, bounded in case of a parent cycle.
    let parents: HashMap<&str, Option<&str>> = entries
        .iter()
        .map(|entry| (entry.id.as_str(), entry.parent.as_deref()))
        .collect();
    let mut active = HashSet::new();
    let mut cursor = head;
    while let Some(id) = cursor {
        if !active.insert(id) {
            break;
        }
        cursor = parents.get(id).copied().flatten();
    }

    let visible: Vec<Node> = entries
        .iter()
        .filter_map(|entry| {
            use crate::octet::history::{Role, Value_};
            let text = entry.tree_text()?;
            let (kind, text) = match &entry.value {
                Value_::Message { role, .. } => match role {
                    // `tree_text` prefixes answers with who spoke; the row's
                    // own styling says that here.
                    Role::User => (NodeKind::User, text),
                    Role::Assistant => (
                        NodeKind::Assistant,
                        text.strip_prefix("Assistant: ").unwrap_or(&text).to_string(),
                    ),
                },
                Value_::Compaction { .. } => (NodeKind::Compaction, text),
                Value_::BranchSummary { .. } => (NodeKind::BranchSummary, text),
                Value_::Marker => return None,
            };
            Some(Node {
                id: entry.id.clone(),
                parent: entry.parent.clone(),
                kind,
                text,
                label: labels.get(&entry.id).cloned(),
                active: active.contains(entry.id.as_str()),
            })
        })
        .collect();
    let parents: HashMap<String, Option<String>> = parents
        .into_iter()
        .map(|(id, parent)| (id.to_string(), parent.map(str::to_string)))
        .collect();
    layout(visible, &parents)
}

/// A row that survived the fold, before the branches are drawn.
struct Node {
    id: String,
    parent: Option<String>,
    kind: NodeKind,
    text: String,
    label: Option<String>,
    active: bool,
}

/// Draws a forest of nodes: linear stretches stay at one level, a branch point
/// indents, and the branch holding the current position comes last.
///
/// `parents` is every entry's parent, hidden ones included: a tool result folds
/// away, but the answer after it is still its child and must hang off the
/// nearest visible ancestor rather than becoming a second root.
fn layout(
    visible: Vec<Node>,
    parents: &HashMap<String, Option<String>>,
) -> (Vec<TreeLine>, Option<usize>) {
    let mut nodes = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut entry_parents = Vec::new();
    for node in &visible {
        index.insert(node.id.as_str(), nodes.len());
        entry_parents.push(
            parents
                .get(node.id.as_str())
                .and_then(Option::as_deref)
                .filter(|parent| *parent != node.id),
        );
        nodes.push(Visible {
            id: node.id.clone(),
            parent: node.parent.clone(),
            kind: node.kind,
            text: node.text.clone(),
            label: node.label.clone(),
            active: node.active,
            children: Vec::new(),
        });
    }
    let parents: HashMap<&str, Option<&str>> = parents
        .iter()
        .map(|(id, parent)| (id.as_str(), parent.as_deref()))
        .collect();

    // Attach each visible node to its nearest visible ancestor.
    let mut nearest: HashMap<&str, Option<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for (child, parent) in entry_parents.into_iter().enumerate() {
        match nearest_visible(parent, &parents, &index, &mut nearest) {
            Some(parent) if parent != child => nodes[parent].children.push(child),
            _ => roots.push(child),
        }
    }

    // Inactive branches first, the active one last.
    let order = |list: &mut Vec<usize>, nodes: &[Visible]| {
        list.sort_by_key(|&node| nodes[node].active);
    };
    order(&mut roots, &nodes);
    for node in 0..nodes.len() {
        let mut children = std::mem::take(&mut nodes[node].children);
        order(&mut children, &nodes);
        nodes[node].children = children;
    }

    let mut lines = Vec::new();
    emit_siblings(&nodes, &roots, &[], &mut lines);

    let current = lines.iter().rposition(|line| line.active);
    if let Some(index) = current {
        lines[index].current = true;
    }
    (lines, current)
}

/// The visible node at or above `start`, walking up through hidden entries.
fn nearest_visible<'a>(
    start: Option<&'a str>,
    parents: &HashMap<&'a str, Option<&'a str>>,
    index: &HashMap<&'a str, usize>,
    memo: &mut HashMap<&'a str, Option<usize>>,
) -> Option<usize> {
    let mut walked = Vec::new();
    let mut cursor = start;
    let found = loop {
        let Some(id) = cursor else { break None };
        if let Some(&found) = memo.get(id) {
            break found;
        }
        if let Some(&found) = index.get(id) {
            break Some(found);
        }
        if walked.len() > parents.len() {
            break None;
        }
        walked.push(id);
        cursor = parents.get(id).copied().flatten();
    };
    for id in walked {
        memo.insert(id, found);
    }
    found
}

fn describe(entry: &Value) -> Option<(NodeKind, String)> {
    match entry["type"].as_str()? {
        "message" => {
            let message = &entry["message"];
            match message["role"].as_str()? {
                "user" => Some((NodeKind::User, crate::sessions::message_text(message))),
                "assistant" => {
                    let text: Vec<&str> = message["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|block| block["type"] == "text")
                        .filter_map(|block| block["text"].as_str())
                        .filter(|text| !text.trim().is_empty())
                        .collect();
                    (!text.is_empty()).then(|| (NodeKind::Assistant, text.join("\n\n")))
                }
                _ => None,
            }
        }
        "compaction" => Some((
            NodeKind::Compaction,
            entry["summary"].as_str().unwrap_or_default().to_string(),
        )),
        "branch_summary" => Some((
            NodeKind::BranchSummary,
            entry["summary"].as_str().unwrap_or_default().to_string(),
        )),
        _ => None,
    }
}

fn emit_siblings(nodes: &[Visible], list: &[usize], gutter: &[Gutter], lines: &mut Vec<TreeLine>) {
    if let [only] = list {
        emit_chain(nodes, *only, gutter.to_vec(), gutter, lines);
        return;
    }
    for (index, &node) in list.iter().enumerate() {
        let last = index + 1 == list.len();
        let mut own = gutter.to_vec();
        own.push(if last { Gutter::Corner } else { Gutter::Tee });
        let mut below = gutter.to_vec();
        below.push(if last { Gutter::Blank } else { Gutter::Pipe });
        emit_chain(nodes, node, own, &below, lines);
    }
}

/// `node` and its single-child descendants share one level; `own` is the
/// gutter of `node` itself, `below` the gutter of everything after it.
fn emit_chain(
    nodes: &[Visible],
    node: usize,
    own: Vec<Gutter>,
    below: &[Gutter],
    lines: &mut Vec<TreeLine>,
) {
    lines.push(line(&nodes[node], own));
    let mut current = node;
    while let [only] = nodes[current].children.as_slice() {
        lines.push(line(&nodes[*only], below.to_vec()));
        current = *only;
    }
    if !nodes[current].children.is_empty() {
        emit_siblings(nodes, &nodes[current].children, below, lines);
    }
}

fn line(node: &Visible, gutter: Vec<Gutter>) -> TreeLine {
    TreeLine {
        id: node.id.clone(),
        parent: node.parent.clone(),
        kind: node.kind,
        text: node.text.clone(),
        gutter,
        active: node.active,
        current: false,
        label: node.label.clone(),
    }
}

/// The first line of the branch that contains `index` (where its connector
/// is), or the closest branch point above.
pub fn branch_start(lines: &[TreeLine], index: usize) -> usize {
    let depth = lines.get(index).map_or(0, |line| line.gutter.len());
    (0..index)
        .rev()
        .find(|&candidate| {
            let line = &lines[candidate];
            line.gutter.len() < depth
                || (line.gutter.len() == depth
                    && matches!(line.gutter.last(), Some(Gutter::Tee | Gutter::Corner)))
        })
        .unwrap_or(0)
}

/// The next line that starts a branch (has a connector), after `index`.
pub fn next_branch(lines: &[TreeLine], index: usize) -> Option<usize> {
    (index + 1..lines.len()).find(|&candidate| {
        matches!(
            lines[candidate].gutter.last(),
            Some(Gutter::Tee | Gutter::Corner)
        )
    })
}

