//! Links from a tool call to another pi session, for example the session of
//! a subagent the tool started. A pi extension names them in its tool
//! result (`details.piGpui.sessionLinks`); a plugin can point at a field of
//! an existing tool's arguments or result (`contributes.sessionLinks`). The
//! transcript shows a button that opens the session, when its project is in
//! the sidebar.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::sessions;

/// `contributes.sessionLinks`: in calls of `tool`, the strings at `field`
/// (`args.…` or `details.…`, arrays are walked) are session files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionLinkRule {
    pub tool: String,
    pub field: String,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkSpec {
    pub file: PathBuf,
    pub label: Option<String>,
}

/// What the app found at a linked file.
#[derive(Clone, Debug)]
pub enum LinkState {
    Checking,
    /// A pi session; `workspace` is its header `cwd`.
    Session {
        workspace: PathBuf,
        title: String,
    },
    /// Why it cannot be opened: a few words for next to the link, and a
    /// sentence for its tooltip.
    Unavailable {
        short: String,
        long: String,
    },
}

/// The projects in the sidebar, for deciding whether a link can open.
#[derive(Default)]
pub struct KnownProjects(pub Vec<PathBuf>);

impl KnownProjects {
    /// The sidebar project a session of `workspace` belongs to.
    pub fn find(&self, workspace: &Path) -> Option<&PathBuf> {
        let workspace = workspace.to_string_lossy();
        self.0
            .iter()
            .find(|project| sessions::same_directory(&workspace, project))
    }
}

/// Links of one tool call: the result's own `details.piGpui.sessionLinks`,
/// then the fields plugins declared for this tool. Without duplicates.
pub fn collect(
    rules: &[SessionLinkRule],
    tool: &str,
    args: &Value,
    details: &Value,
) -> Vec<LinkSpec> {
    let mut links = Vec::new();
    for item in details["piGpui"]["sessionLinks"]
        .as_array()
        .into_iter()
        .flatten()
    {
        match item {
            Value::String(file) => push(&mut links, file, None),
            Value::Object(_) => {
                if let Some(file) = item["file"].as_str() {
                    push(&mut links, file, item["label"].as_str().map(str::to_string));
                }
            }
            _ => {}
        }
    }
    for rule in rules.iter().filter(|rule| rule.tool == tool) {
        let (root, path) = match rule.field.split_once('.') {
            Some(("args", path)) => (args, path),
            Some(("details", path)) => (details, path),
            _ => continue,
        };
        let mut found = Vec::new();
        walk(root, &path.split('.').collect::<Vec<_>>(), &mut found);
        for file in found {
            push(&mut links, &file, rule.label.clone());
        }
    }
    links
}

fn push(links: &mut Vec<LinkSpec>, file: &str, label: Option<String>) {
    let file = file.trim();
    if file.is_empty() {
        return;
    }
    let file = match file.strip_prefix("~/") {
        Some(rest) => match sessions::home_directory() {
            Some(home) => home.join(rest),
            None => PathBuf::from(file),
        },
        None => PathBuf::from(file),
    };
    if !links.iter().any(|link| link.file == file) {
        links.push(LinkSpec { file, label });
    }
}

/// Strings at `path` under `value`; arrays on the way are walked.
fn walk(value: &Value, path: &[&str], found: &mut Vec<String>) {
    match value {
        Value::Array(items) => {
            for item in items {
                walk(item, path, found);
            }
        }
        _ => match path.split_first() {
            None => {
                if let Some(text) = value.as_str() {
                    found.push(text.to_string());
                }
            }
            Some((key, rest)) => walk(&value[*key], rest, found),
        },
    }
}

/// Reads the session header and title. Blocks on the filesystem.
///
/// octet keeps a workspace's path only as the hash naming its folder, so the
/// project is found by hashing the ones the app knows (`known`).
pub fn inspect(file: &Path, known: &[PathBuf]) -> LinkState {
    let shown = sessions::display_path(file);
    let handle = match File::open(file) {
        Ok(handle) => handle,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return unavailable("file not found", format!("{shown} doesn't exist."));
        }
        Err(error) => {
            return unavailable("can't be read", format!("{shown} can't be read: {error}."));
        }
    };
    let mut first = Vec::new();
    if let Err(error) = BufReader::new(handle).read_until(b'\n', &mut first) {
        return unavailable("can't be read", format!("{shown} can't be read: {error}."));
    }
    // octet's first line is the session's config entry; a file that is not one
    // is not a session.
    let header: Option<Value> = serde_json::from_slice(sessions::trim_line(&first)).ok();
    let is_session = header
        .as_ref()
        .is_some_and(|header| header["type"] == "entry");
    if !is_session {
        return unavailable(
            "not a session",
            format!("{shown} isn't a session file."),
        );
    }
    let Some(workspace) = crate::octet::sessions::workspace_of(file, known) else {
        return unavailable(
            "project not in the sidebar",
            format!("{shown} belongs to a project the sidebar does not list."),
        );
    };
    let title = crate::octet::sessions::summary(file)
        .map(|session| session.title)
        .unwrap_or_else(|| {
            file.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
    LinkState::Session { workspace, title }
}

fn unavailable(short: &str, long: String) -> LinkState {
    LinkState::Unavailable {
        short: short.to_string(),
        long,
    }
}

