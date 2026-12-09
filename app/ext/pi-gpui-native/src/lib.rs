//! The app's Rust: what `App.tsx` imports from `pi-gpui-native`. It is a thin
//! shell over `pi-core`, which holds the octet engine and the session store
//! the desktop app links too, so both front ends read the same files.

use nsh_core::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use pi_core::octet::history::{Part, Role, Value_};

mod updater;

/// What the nshm exports to TSX.
#[native_module("pi-gpui-native")]
fn native(registry: &mut Registry) {
    registry
        .module::<Backend>()
        .class::<Session>()
        .class::<Plugins>()
        .class::<updater::Updater>();
}

/// The backend, as TSX sees it.
#[module]
pub struct Backend;

#[module]
impl Backend {
    /// The octet version this build links.
    pub fn octet_version() -> String {
        pi_core::octet::VERSION.to_owned()
    }

    /// Where the settings file lives, as the desktop app writes it.
    pub fn settings_path() -> String {
        pi_core::sessions::app_data_directory()
            .map(|directory| directory.join("settings.json").display().to_string())
            .unwrap_or_default()
    }

    /// Where the app keeps its data.
    pub fn data_directory() -> String {
        pi_core::sessions::app_data_directory()
            .map(|directory| directory.display().to_string())
            .unwrap_or_default()
    }

    /// Where octet keeps its sessions.
    pub fn sessions_root() -> String {
        pi_core::octet::sessions::root().display().to_string()
    }

    /// Every project octet has sessions for, newest first.
    ///
    /// octet names a workspace's folder by a hash of its path, so the projects
    /// come from the app's own state file: each is hashed and its folder read.
    pub fn workspaces() -> String {
        let mut rows: Vec<serde_json::Value> =
            pi_core::octet::sessions::workspaces_among(&known_projects())
                .into_iter()
                .filter_map(|(workspace, directory)| {
                    let sessions = pi_core::octet::sessions::list_in(&directory);
                    let first = sessions.first()?;
                    Some(serde_json::json!({
                        "path": workspace.display().to_string(),
                        "name": workspace
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| workspace.display().to_string()),
                        "sessions": sessions.len(),
                        "updated": first.updated_unix_ms.unwrap_or(0),
                    }))
                })
                .collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row["updated"].as_u64().unwrap_or(0)));
        serde_json::Value::Array(rows).to_string()
    }

    /// Adds a project to the app's list, so its sessions show up.
    pub fn add_project(path: String) -> bool {
        let mut projects = known_projects();
        let path = PathBuf::from(path);
        if projects.contains(&path) {
            return true;
        }
        projects.push(path);
        save_projects(&projects)
    }

    /// Drops a project from the app's list. Its session files are left alone.
    pub fn remove_project(path: String) -> bool {
        let path = PathBuf::from(path);
        let projects: Vec<PathBuf> = known_projects()
            .into_iter()
            .filter(|project| project != &path)
            .collect();
        save_projects(&projects)
    }

    /// The sessions of a workspace, newest first.
    pub fn sessions(workspace: String, limit: u32) -> String {
        let sessions = pi_core::sessions::list_for_sidebar(Path::new(&workspace), limit as usize);
        let rows: Vec<serde_json::Value> = sessions
            .into_iter()
            .map(|session| {
                let modified = session
                    .modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_millis() as u64)
                    .unwrap_or(0);
                serde_json::json!({
                    "id": session.path.display().to_string(),
                    "path": session.path.display().to_string(),
                    "title": session.title,
                    "modified": modified,
                    "age": pi_core::sessions::relative_age(session.modified),
                })
            })
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// The settings file, as the app reads it.
    pub fn settings() -> String {
        let path = pi_core::sessions::app_data_directory()
            .map(|directory| directory.join("settings.json"));
        let text = path
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        let value: serde_json::Value = serde_json::from_str(&pi_core::settings::strip_jsonc(&text))
            .unwrap_or(serde_json::Value::Null);
        serde_json::json!({
            "theme": value["theme"].as_str().unwrap_or("system"),
            "uiFont": value["ui_font_family"].as_str().unwrap_or(".SystemUIFont"),
            "agentSize": value["agent_font_size"].as_f64().unwrap_or(14.0),
            "codeFont": value["buffer_font_family"].as_str().unwrap_or("JetBrains Mono NL"),
            "codeSize": value["buffer_font_size"].as_f64().unwrap_or(12.0),
        })
        .to_string()
    }

    /// Writes one top-level setting, keeping the rest of the file byte for
    /// byte, comments included.
    pub fn set_setting(key: String, value: String) -> bool {
        let Some(path) = pi_core::sessions::app_data_directory()
            .map(|directory| directory.join("settings.json"))
        else {
            return false;
        };
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let parsed: serde_json::Value =
            serde_json::from_str(&value).unwrap_or(serde_json::Value::String(value));
        let next = pi_core::settings::set_top_level_value(&text, &key, &parsed);
        std::fs::write(&path, next).is_ok()
    }

    /// The transcript of a session file, oldest first: what the list draws.
    pub fn transcript(path: String) -> String {
        let Ok(view) = pi_core::octet::history::read(Path::new(&path)) else {
            return "[]".to_owned();
        };
        let rows: Vec<serde_json::Value> = view
            .active_branch()
            .into_iter()
            .filter_map(|entry| {
                let at = entry.at_unix_ms;
                match &entry.value {
                    Value_::Message { role, parts, .. } => {
                        let text: String = parts
                            .iter()
                            .filter_map(|part| match part {
                                Part::Text(text) => Some(text.as_str()),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join("");
                        let thinking: Vec<&str> = parts
                            .iter()
                            .filter_map(|part| match part {
                                Part::Reasoning(text) => Some(text.as_str()),
                                _ => None,
                            })
                            .collect();
                        let tools: Vec<serde_json::Value> = parts
                            .iter()
                            .filter_map(|part| match part {
                                Part::ToolCall { id, name, args } => Some(serde_json::json!({
                                    "id": id,
                                    "name": name,
                                    "detail": args.to_string(),
                                })),
                                Part::ToolResult {
                                    id,
                                    name,
                                    text,
                                    is_error,
                                } => Some(serde_json::json!({
                                    "id": id,
                                    "name": name.clone().unwrap_or_default(),
                                    "output": text,
                                    "failed": is_error,
                                })),
                                _ => None,
                            })
                            .collect();
                        Some(serde_json::json!({
                            "kind": match role {
                                Role::User => "user",
                                Role::Assistant => "assistant",
                            },
                            "text": text,
                            "thinking": thinking,
                            "tools": tools,
                            "at": at,
                        }))
                    }
                    Value_::Compaction { summary } => Some(serde_json::json!({
                        "kind": "summary",
                        "headline": "Context compacted",
                        "detail": summary,
                        "at": at,
                    })),
                    Value_::BranchSummary { summary, .. } => Some(serde_json::json!({
                        "kind": "summary",
                        "headline": "Summary of the branch you left",
                        "detail": summary,
                        "at": at,
                    })),
                    _ => None,
                }
            })
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// Opens a file in whatever the system uses for it: the settings file, a
    /// session's transcript, a theme.
    pub fn open_file(path: String) -> bool {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(target_os = "windows") {
            "explorer"
        } else {
            "xdg-open"
        };
        std::process::Command::new(opener)
            .arg(&path)
            .spawn()
            .is_ok()
    }

    /// Reveals a folder in the system's file manager.
    pub fn open_folder(path: String) -> bool {
        Self::open_file(path)
    }

    /// Where a pasted image goes: `$TMPDIR/pi-clipboard-<id>.<extension>`,
    /// exactly where pi's terminal UI puts it, so a message reads the same
    /// in both. `data` is the image as base64, `mime` its media type: TIFF and
    /// BMP (what macOS screenshots often carry) are written as PNG, which every
    /// model and pi's `read` tool understand. Empty when it could not be saved.
    pub fn attach_image(data: String, mime: String) -> String {
        let Some(bytes) = base64_decode(&data) else {
            return String::new();
        };
        let (extension, convert) = match mime.as_str() {
            "image/jpeg" | "image/jpg" => ("jpg", false),
            "image/webp" => ("webp", false),
            "image/gif" => ("gif", false),
            "image/tiff" => ("tiff", true),
            "image/bmp" => ("bmp", true),
            _ => ("png", false),
        };
        let path = std::env::temp_dir().join(format!("pi-clipboard-{}.{extension}", unique_id()));
        if std::fs::write(&path, &bytes).is_err() {
            return String::new();
        }
        if !convert {
            return path.display().to_string();
        }
        // `sips` is the only converter on a Mac; elsewhere the file is kept as
        // it came, so a model that reads it still gets the picture.
        let png = path.with_extension("png");
        let converted = std::process::Command::new("sips")
            .args(["-s", "format", "png"])
            .arg(&path)
            .arg("--out")
            .arg(&png)
            .output();
        let _ = std::fs::remove_file(&path);
        match converted {
            Ok(output) if output.status.success() => png.display().to_string(),
            _ => path.display().to_string(),
        }
    }

    /// A short, stable path for a file that goes into a message: a temporary
    /// symlink named as the file is, so the message reads well while the
    /// original stays where it is. Empty when the file has no name.
    pub fn attach_file(path: String) -> String {
        let original = std::path::Path::new(&path);
        let Some(name) = original.file_name() else {
            return String::new();
        };
        let directory = std::env::temp_dir()
            .join("pi-gpui-attachments")
            .join(unique_id());
        if std::fs::create_dir_all(&directory).is_err() {
            return String::new();
        }
        let link = directory.join(name);
        let created = std::os::unix::fs::symlink(original, &link).is_ok();
        if created {
            link.display().to_string()
        } else {
            String::new()
        }
    }

    /// Bytes that go into a message without a file behind them (a PDF copied
    /// from a viewer): written under the attachments folder with `name`, so the
    /// message can name it. Empty when it could not be written.
    pub fn attach_bytes(data: String, name: String) -> String {
        let Some(name) = std::path::Path::new(&name).file_name() else {
            return String::new();
        };
        let Some(bytes) = base64_decode(&data) else {
            return String::new();
        };
        let directory = std::env::temp_dir()
            .join("pi-gpui-attachments")
            .join(unique_id());
        if std::fs::create_dir_all(&directory).is_err() {
            return String::new();
        }
        let path = directory.join(name);
        match std::fs::write(&path, bytes) {
            Ok(()) => path.display().to_string(),
            Err(_) => String::new(),
        }
    }

    /// Syntax colors for a file's diff lines, as ranges within each line.
    /// `colors` is the same JSON `highlight` takes.
    pub fn highlight_diff(path: String, lines: String, colors: String) -> String {
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&lines) else {
            return "[]".to_owned();
        };
        let lines: Vec<pi_core::diff::DiffLine> = parsed
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        let kind = match row["kind"].as_str()? {
                            "hunk" => pi_core::diff::LineKind::Hunk,
                            "context" => pi_core::diff::LineKind::Context,
                            "added" => pi_core::diff::LineKind::Added,
                            "removed" => pi_core::diff::LineKind::Removed,
                            _ => return None,
                        };
                        Some(pi_core::diff::DiffLine {
                            kind,
                            text: row["text"].as_str().unwrap_or_default().to_owned(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let syntax = syntax_colors(&colors);
        let texts: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
        let spans = pi_core::diff::line_highlights(&path, &lines, &texts, &syntax);
        serde_json::Value::Array(
            spans
                .into_iter()
                .map(|runs| {
                    serde_json::Value::Array(
                        runs.into_iter()
                            .map(|(range, (r, g, b))| {
                                serde_json::json!({
                                    "start": range.start,
                                    "end": range.end,
                                    "color": format!("#{r:02x}{g:02x}{b:02x}"),
                                })
                            })
                            .collect(),
                    )
                })
                .collect(),
        )
        .to_string()
    }

    /// The workspace's changes, as the Changes panel draws them.
    pub fn changes(workspace: String) -> String {
        let Ok(files) = pi_core::diff::changes(Path::new(&workspace)) else {
            return "[]".to_owned();
        };
        let rows: Vec<serde_json::Value> = files
            .into_iter()
            .map(|file| {
                serde_json::json!({
                    "path": file.path,
                    "oldPath": file.old_path,
                    "status": match file.status {
                        pi_core::diff::FileStatus::Modified => "modified",
                        pi_core::diff::FileStatus::Added => "added",
                        pi_core::diff::FileStatus::Deleted => "deleted",
                        pi_core::diff::FileStatus::Renamed => "renamed",
                        pi_core::diff::FileStatus::Untracked => "untracked",
                    },
                    "binary": file.binary,
                    "additions": file.additions,
                    "deletions": file.deletions,
                    "lines": file.lines.into_iter().map(|line| serde_json::json!({
                        "kind": match line.kind {
                            pi_core::diff::LineKind::Hunk => "hunk",
                            pi_core::diff::LineKind::Context => "context",
                            pi_core::diff::LineKind::Added => "added",
                            pi_core::diff::LineKind::Removed => "removed",
                        },
                        "text": line.text,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// The entries of one folder, folders first, each with git's mark on it
    /// and, for a changed text file, the lines added and removed.
    pub fn directory(path: String, workspace: String) -> String {
        let entries = pi_core::file_tree::read_directory(Path::new(&path)).unwrap_or_default();
        let git = pi_core::file_tree::git_state(Path::new(&workspace));
        let rows: Vec<serde_json::Value> = entries
            .into_iter()
            .map(|entry| {
                let status = git.status(&entry.path).map(|status| match status {
                    pi_core::diff::FileStatus::Modified => "modified",
                    pi_core::diff::FileStatus::Added => "added",
                    pi_core::diff::FileStatus::Deleted => "deleted",
                    pi_core::diff::FileStatus::Renamed => "renamed",
                    pi_core::diff::FileStatus::Untracked => "untracked",
                });
                let (additions, deletions) = if entry.is_dir {
                    (0, 0)
                } else {
                    git.line_changes
                        .get(&entry.path)
                        .copied()
                        .unwrap_or_default()
                };
                serde_json::json!({
                    "name": entry.name,
                    "path": entry.path.display().to_string(),
                    "isDir": entry.is_dir,
                    "status": status,
                    "additions": additions,
                    "deletions": deletions,
                    "ignored": git.is_ignored(&entry.path),
                })
            })
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// Searches the sessions of every workspace. `query` is JSON: text,
    /// caseSensitive, wholeWord, regex. Returns the hits grouped by session.
    pub fn search(query: String) -> String {
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&query) else {
            return "[]".to_owned();
        };
        let query = pi_core::session_search::Query {
            text: parsed["text"].as_str().unwrap_or_default().to_owned(),
            case_sensitive: parsed["caseSensitive"].as_bool().unwrap_or(false),
            whole_word: parsed["wholeWord"].as_bool().unwrap_or(false),
            regex: parsed["regex"].as_bool().unwrap_or(false),
        };
        let Ok(Some(compiled)) = query.compile() else {
            return "[]".to_owned();
        };
        let workspaces: Vec<PathBuf> = Self::workspaces()
            .parse::<serde_json::Value>()
            .ok()
            .and_then(|value| {
                value.as_array().map(|rows| {
                    rows.iter()
                        .filter_map(|row| row["path"].as_str())
                        .map(PathBuf::from)
                        .collect()
                })
            })
            .unwrap_or_default();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let results = pi_core::session_search::search(&workspaces, &compiled, &cancel);
        let rows: Vec<serde_json::Value> = results
            .sessions
            .into_iter()
            .map(|session| {
                serde_json::json!({
                    "sessionId": session.path.display().to_string(),
                    "sessionTitle": session.title,
                    "project": session
                        .workspace
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    "matches": session.hits.into_iter().map(|hit| {
                        // The excerpt with its match split out, so TSX can
                        // mark it without measuring bytes.
                        let (before, matched, after) = match hit.ranges.first() {
                            Some(range) => (
                                hit.excerpt[..range.start].to_string(),
                                hit.excerpt[range.clone()].to_string(),
                                hit.excerpt[range.end..].to_string(),
                            ),
                            None => (hit.excerpt.clone(), String::new(), String::new()),
                        };
                        serde_json::json!({
                            "before": before,
                            "match": matched,
                            "after": after,
                        })
                    }).collect::<Vec<_>>(),
                })
            })
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// A session's tree, flattened into lines: each entry's kind, its text,
    /// the connectors to its left, and whether it is on the active path.
    pub fn session_tree(path: String) -> String {
        let Ok(view) = pi_core::octet::history::read(Path::new(&path)) else {
            return "[]".to_owned();
        };
        let (lines, current) =
            pi_core::tree::from_session(&view.entries, &view.labels, view.head.as_deref());
        serde_json::Value::Array(
            lines
                .into_iter()
                .enumerate()
                .map(|(index, line)| {
                    serde_json::json!({
                        "id": line.id,
                        "parent": line.parent,
                        "kind": match line.kind {
                            pi_core::tree::NodeKind::User => "user",
                            pi_core::tree::NodeKind::Assistant => "assistant",
                            pi_core::tree::NodeKind::Compaction => "compaction",
                            pi_core::tree::NodeKind::BranchSummary => "branchSummary",
                        },
                        "text": line.text,
                        "gutter": line.gutter.iter().map(|gutter| match gutter {
                            pi_core::tree::Gutter::Pipe => "pipe",
                            pi_core::tree::Gutter::Blank => "blank",
                            pi_core::tree::Gutter::Tee => "tee",
                            pi_core::tree::Gutter::Corner => "corner",
                        }).collect::<Vec<_>>(),
                        "active": line.active,
                        "current": line.current,
                        "label": line.label,
                        "index": index,
                    })
                })
                .collect(),
        )
        .to_string()
    }

    /// Colored ranges for a code block, or `[]` for an unknown language or a
    /// block too large to highlight. `colors` is JSON: one hex string per
    /// scope group.
    pub fn highlight(code: String, language: String, colors: String) -> String {
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&colors) else {
            return "[]".to_owned();
        };
        let rgb = |key: &str, fallback: (u8, u8, u8)| -> (u8, u8, u8) {
            parsed[key].as_str().and_then(parse_hex).unwrap_or(fallback)
        };
        let syntax = syntax_colors(&colors);
        let Some(spans) = pi_core::highlight::highlight(&code, Some(&language), &syntax) else {
            return "[]".to_owned();
        };
        serde_json::Value::Array(
            spans
                .into_iter()
                .map(|(range, (r, g, b))| {
                    serde_json::json!({
                        "start": range.start,
                        "end": range.end,
                        "color": format!("#{r:02x}{g:02x}{b:02x}"),
                    })
                })
                .collect(),
        )
        .to_string()
    }

    /// A message parsed as Markdown, as the tree the transcript walks: one
    /// node per block, each inline run carrying its style.
    pub fn markdown(source: String) -> String {
        let nodes = pi_core::markdown::parse(&source);
        serde_json::Value::Array(nodes.iter().map(node_json).collect()).to_string()
    }

    /// octet's extension bundles: what is installed, and what it offers.
    pub fn extensions() -> String {
        let installed: Vec<serde_json::Value> = pi_core::octet::extensions::installed()
            .into_iter()
            .map(|bundle| {
                serde_json::json!({
                    "id": bundle.id,
                    "version": bundle.version,
                    "requiresOctet": bundle.requires_octet,
                    "source": bundle.source,
                })
            })
            .collect();
        let official: Vec<serde_json::Value> = pi_core::octet::extensions::official()
            .iter()
            .map(|bundle| {
                serde_json::json!({
                    "id": bundle.id,
                    "summary": bundle.summary,
                    "installed": installed.iter().any(|row| row["id"] == bundle.id),
                })
            })
            .collect();
        serde_json::json!({ "installed": installed, "official": official }).to_string()
    }

    /// Installs, updates or removes one bundle.
    pub fn extension_action(action: String, id: String) -> String {
        use pi_core::octet::extensions::{Action, run};
        let action = match action.as_str() {
            "install" => Action::Install(id),
            "update" => Action::Update(id),
            "remove" => Action::Remove(id),
            other => return format!("unknown action: {other}"),
        };
        run(&action).text()
    }

    /// The sessions a tool call points at: the result's own
    /// `details.piGpui.sessionLinks`, then the fields plugins declared.
    /// Each is checked, so a link says whether it can open.
    pub fn session_links(tool: String, args: String, details: String) -> String {
        let rules: Vec<pi_core::session_links::SessionLinkRule> = plugins_rules();
        let args: serde_json::Value = serde_json::from_str(&args).unwrap_or_default();
        let details: serde_json::Value = serde_json::from_str(&details).unwrap_or_default();
        let known = known_projects();
        let rows: Vec<serde_json::Value> = pi_core::session_links::collect(
            &rules, &tool, &args, &details,
        )
        .into_iter()
        .map(|link| {
            let state = pi_core::session_links::inspect(&link.file, &known);
            serde_json::json!({
                "file": link.file.display().to_string(),
                "label": link.label,
                "state": match state {
                    pi_core::session_links::LinkState::Session { workspace, title } => {
                        serde_json::json!({
                            "kind": "session",
                            "workspace": workspace.display().to_string(),
                            "title": title,
                        })
                    }
                    pi_core::session_links::LinkState::Unavailable { short, long } => {
                        serde_json::json!({ "kind": "unavailable", "short": short, "long": long })
                    }
                    pi_core::session_links::LinkState::Checking => {
                        serde_json::json!({ "kind": "checking" })
                    }
                },
            })
        })
        .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// The models octet's catalog offers: id, name, and the provider's label.
    pub fn models() -> String {
        let Ok(catalog) = pi_core::octet::models::catalog() else {
            return "[]".to_owned();
        };
        let rows: Vec<serde_json::Value> = catalog
            .models()
            .map(|spec| {
                serde_json::json!({
                    "id": spec.id.0,
                    "name": spec.display_name.clone().unwrap_or_else(|| spec.api_name.clone()),
                    "provider": spec.endpoint.0,
                })
            })
            .collect();
        serde_json::Value::Array(rows).to_string()
    }
}

/// The app's plugins: what they declare, and the processes behind them.
///
/// A plugin starts on first use and speaks JSON lines over stdio. Nothing here
/// blocks: `drain` reads what arrived since the last call.
#[class]
pub struct Plugins {
    host: std::sync::Mutex<pi_core::plugins::Host>,
}

#[class]
impl Plugins {
    /// Reads every manifest, without starting anything.
    pub fn new() -> Self {
        Plugins {
            host: std::sync::Mutex::new(pi_core::plugins::Host::discover()),
        }
    }

    /// What the plugins declare: commands, settings, and the manifests that
    /// could not be read.
    pub fn catalog(&self) -> String {
        let host = self.host.lock().unwrap();
        let commands: Vec<serde_json::Value> = host
            .commands()
            .into_iter()
            .map(|command| {
                serde_json::json!({
                    "id": command.id,
                    "pluginId": command.plugin_id,
                    "title": command.title,
                    "icon": command.icon,
                    "keybinding": command.keybinding,
                    "inComposer": command.in_composer,
                })
            })
            .collect();
        let settings: Vec<serde_json::Value> = host
            .settings()
            .into_iter()
            .map(|setting| {
                serde_json::json!({
                    "key": setting.key,
                    "pluginId": setting.plugin_id,
                    "title": setting.title,
                    "description": setting.description,
                    "kind": match setting.kind {
                        pi_core::plugins::SettingKind::Text => serde_json::json!({ "type": "text" }),
                        pi_core::plugins::SettingKind::Number { min, max } => {
                            serde_json::json!({ "type": "number", "min": min, "max": max })
                        }
                        pi_core::plugins::SettingKind::Toggle => serde_json::json!({ "type": "toggle" }),
                        pi_core::plugins::SettingKind::Choice(options) => {
                            serde_json::json!({ "type": "choice", "options": options })
                        }
                    },
                    "default": setting.default,
                })
            })
            .collect();
        serde_json::json!({
            "commands": commands,
            "settings": settings,
            "errors": host.errors(),
        })
        .to_string()
    }

    /// Runs a command a plugin declared, starting the plugin if needed.
    pub fn run_command(&self, command: String, workspace: String, session: String) -> String {
        let mut host = self.host.lock().unwrap();
        let workspace = (!workspace.is_empty()).then_some(workspace);
        let session = (!session.is_empty()).then_some(session);
        match host.run_command(&command, workspace, session) {
            Ok(()) => String::new(),
            Err(error) => error,
        }
    }

    /// The questions plugins are waiting on: id, the tool call it belongs to,
    /// and, for a form, its questions.
    pub fn prompts(&self) -> String {
        let host = self.host.lock().unwrap();
        let rows: Vec<serde_json::Value> = host
            .prompts()
            .iter()
            .map(|prompt| {
                serde_json::json!({
                    "pluginId": prompt.plugin_id,
                    "id": prompt.id,
                    "callId": prompt.call_id,
                    "title": prompt.title,
                    "description": prompt.description,
                    "placeholder": prompt.placeholder,
                    "submitLabel": prompt.submit_label,
                    "secret": prompt.secret,
                    "form": prompt.form.as_ref().map(|form| {
                        serde_json::json!({
                            "questions": form.questions.iter().map(|question| {
                                serde_json::json!({
                                    "id": question.id,
                                    "title": question.title,
                                    "description": question.description,
                                    "multiple": question.multiple,
                                    "allowText": question.allow_text,
                                    "required": question.required,
                                    "placeholder": question.placeholder,
                                    "options": question.options.iter().map(|option| {
                                        serde_json::json!({
                                            "label": option.label,
                                            "description": option.description,
                                        })
                                    }).collect::<Vec<_>>(),
                                })
                            }).collect::<Vec<_>>(),
                        })
                    }),
                })
            })
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// Answers a `prompt.input`: the text goes to the plugin, never to the
    /// transcript.
    pub fn answer_prompt(&self, plugin_id: String, id: String, value: String) -> String {
        self.answer(plugin_id, id, pi_core::plugins::Answer::Text(value))
    }

    /// Answers a `prompt.form`: `answers` is JSON, one entry per question.
    pub fn answer_form(&self, plugin_id: String, id: String, answers: String) -> String {
        let Ok(answers) = serde_json::from_str::<serde_json::Value>(&answers) else {
            return "answers must be JSON".to_owned();
        };
        self.answer(plugin_id, id, pi_core::plugins::Answer::Form(answers))
    }

    /// Cancels a prompt: the plugin learns nobody is answering.
    pub fn cancel_prompt(&self, plugin_id: String, id: String) -> String {
        self.answer(
            plugin_id,
            id,
            pi_core::plugins::Answer::Cancelled {
                answers: None,
                closed: false,
            },
        )
    }

    /// A tool call ended: its questions have nobody to answer anymore.
    pub fn close_prompts_for_call(&self, call_id: String) {
        self.host.lock().unwrap().close_prompts_for_call(&call_id);
    }

    /// Starts the plugins that asked to start with the app.
    pub fn start_startup(&self) {
        self.host.lock().unwrap().start_startup_plugins();
    }

    /// What the plugins said since the last call, as JSON: `record`,
    /// `malformed` and `exited` events.
    pub fn drain(&self) -> String {
        let mut host = self.host.lock().unwrap();
        let events: Vec<serde_json::Value> = host
            .drain()
            .into_iter()
            .map(|event| match event {
                pi_core::plugins::Event::Record { plugin_id, message } => serde_json::json!({
                    "kind": "record",
                    "pluginId": plugin_id,
                    "message": message,
                }),
                pi_core::plugins::Event::Malformed { plugin_id, line } => serde_json::json!({
                    "kind": "malformed",
                    "pluginId": plugin_id,
                    "line": line,
                }),
                pi_core::plugins::Event::Exited {
                    plugin_id,
                    status,
                    stderr_tail,
                } => serde_json::json!({
                    "kind": "exited",
                    "pluginId": plugin_id,
                    "status": status,
                    "stderr": stderr_tail,
                }),
            })
            .collect();
        serde_json::Value::Array(events).to_string()
    }
}

/// A live octet session, as TSX drives it: send a prompt, steer a run, stop it,
/// compact the context. Its events arrive on a channel the app polls.
#[class]
pub struct Session {
    inner: Mutex<Option<Live>>,
}

struct Live {
    handle: pi_core::octet::session::SessionHandle,
    events: futures::channel::mpsc::UnboundedReceiver<pi_core::octet::OctetEvent>,
    file: PathBuf,
    /// Where a fork's session file goes.
    workspace: PathBuf,
    model: pi_core::octet_ai::Model,
    /// The selector the agent is thinking at, as the picker names it.
    reasoning: String,
    /// Cards octet is waiting on, by tool call id.
    approvals: std::collections::BTreeMap<String, pi_core::octet::ApprovalRequest>,
}

#[class]
impl Session {
    /// A session that has not started yet.
    pub fn new() -> Self {
        Session {
            inner: Mutex::new(None),
        }
    }

    /// Starts octet on `workspace`, writing to `session_file` (empty: a new
    /// one). The model is the catalog's first unless `model` names another.
    pub fn start(&mut self, workspace: String, session_file: String, model: String) -> String {
        let workspace = PathBuf::from(workspace);
        let file = if session_file.is_empty() {
            let directory = pi_core::octet::sessions::workspace_dir(&workspace);
            let _ = std::fs::create_dir_all(&directory);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis())
                .unwrap_or(0);
            directory.join(format!("{stamp}.jsonl"))
        } else {
            PathBuf::from(session_file)
        };
        let model = if model.is_empty() {
            let first = pi_core::octet::models::catalog()
                .ok()
                .and_then(|catalog| catalog.models().next().map(|spec| spec.id.0.clone()));
            match first.and_then(|id| pi_core::octet::models::resolve(&id).ok()) {
                Some(model) => model,
                None => return "octet's catalog has no models".to_owned(),
            }
        } else {
            match pi_core::octet::models::resolve(&model) {
                Ok(model) => model,
                Err(error) => return error,
            }
        };
        let config = pi_core::octet::session::SessionConfig {
            workspace: workspace.clone(),
            session_file: file.clone(),
            system: String::new(),
            model: model.clone(),
        };
        let (handle, events) = pi_core::octet::session::start(config);
        let reasoning = pi_core::octet::session::initial_reasoning(&model)
            .provider_value()
            .unwrap_or("off")
            .to_string();
        *self.inner.lock().unwrap() = Some(Live {
            handle,
            events,
            file: file.clone(),
            workspace,
            model,
            reasoning,
            approvals: std::collections::BTreeMap::new(),
        });
        file.display().to_string()
    }

    /// Sends a prompt. While a run is going the message steers it instead.
    pub fn prompt(&self, text: String, steering: bool) -> bool {
        let guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_ref() else {
            return false;
        };
        let result = if steering {
            live.handle.steer(text)
        } else {
            live.handle.prompt(text)
        };
        result.is_ok()
    }

    /// Stops the run in flight.
    pub fn cancel(&self) -> bool {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .is_some_and(|live| live.handle.cancel().is_ok())
    }

    /// Moves the session's head to `id`, as the tree's Enter does: on a user
    /// message the session continues from before it. Empty on success,
    /// otherwise what octet said.
    pub fn navigate(&self, id: String, summarize: bool) -> String {
        let guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_ref() else {
            return "Start a session before moving in its tree.".to_owned();
        };
        live.handle
            .navigate(id, summarize)
            .err()
            .unwrap_or_default()
    }

    /// Copies the branch ending at `checkpoint` (empty: the whole session)
    /// into a fresh session file. `edit` is the user message the fork cuts
    /// before, which goes back into the composer. Empty on success: the new
    /// file arrives as the `forked` event.
    pub fn fork(&self, checkpoint: String, edit: String) -> String {
        let guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_ref() else {
            return "Start a session before forking it.".to_owned();
        };
        let directory = pi_core::octet::sessions::workspace_dir(&live.workspace);
        if let Err(error) = std::fs::create_dir_all(&directory) {
            return format!("could not create {0}: {1}", directory.display(), error);
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0);
        let to = directory.join(format!("{stamp}.jsonl"));
        let checkpoint = (!checkpoint.is_empty()).then_some(checkpoint);
        let edit = (!edit.is_empty()).then_some(edit);
        match live.handle.fork_to(checkpoint, edit, to) {
            Ok(()) => String::new(),
            Err(error) => error,
        }
    }

    /// Replaces older history with a summary.
    pub fn compact(&self) -> bool {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .is_some_and(|live| live.handle.compact(None).is_ok())
    }

    /// The events that arrived since the last call, as JSON: `delta`,
    /// `tool_started`, `tool_finished`, `turn_finished`, `failed`.
    pub fn drain(&self) -> String {
        let mut guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_mut() else {
            return "[]".to_owned();
        };
        let mut out = Vec::new();
        while let Ok(event) = live.events.try_recv() {
            match &event {
                pi_core::octet::OctetEvent::Approval(request) => {
                    live.approvals.insert(request.id.clone(), request.clone());
                }
                // The runtime applied a switch the UI asked for: its model and
                // level are the ones the next request is built from.
                pi_core::octet::OctetEvent::Model { id } => {
                    if let Ok(model) = pi_core::octet::models::resolve(id) {
                        live.model = model;
                    }
                }
                pi_core::octet::OctetEvent::Reasoning(value) => {
                    live.reasoning = value.clone();
                }
                _ => {}
            }
            out.push(event_json(event));
        }
        serde_json::Value::Array(out).to_string()
    }

    /// The open session's token usage, as the composer's ring reads it:
    /// contextTokens, contextWindow, input, output, cost.
    pub fn usage(&self) -> String {
        let guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_ref() else {
            return "{}".to_owned();
        };
        let Ok(view) = pi_core::octet::history::read(&live.file) else {
            return "{}".to_owned();
        };
        let Ok(session) = pi_core::octet_agent::Session::open_read_only(&live.file) else {
            return "{}".to_owned();
        };
        let totals = pi_core::octet::history::usage_with_context(&session, None);
        let _ = view;
        serde_json::json!({
            "contextTokens": totals.context_tokens,
            "contextWindow": totals.context_window,
            "input": totals.input,
            "output": totals.output,
            "cost": totals.cost_microdollars.map(|micros| micros as f64 / 1_000_000.0),
        })
        .to_string()
    }

    /// The reasoning levels the session's model accepts: label and value.
    pub fn reasoning_levels(&self) -> String {
        let guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_ref() else {
            return "[]".to_owned();
        };
        let levels = pi_core::octet::reasoning::levels(&live.model);
        serde_json::Value::Array(
            levels
                .into_iter()
                .map(|level| serde_json::json!({ "label": level.label, "value": level.value }))
                .collect(),
        )
        .to_string()
    }

    /// Sets the session's thinking level.
    pub fn set_reasoning(&self, value: String) -> bool {
        let mut guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_mut() else {
            return false;
        };
        if live.handle.set_reasoning(value.clone()).is_err() {
            return false;
        }
        live.reasoning = value;
        true
    }

    /// Switches the session to another catalog model, between runs, and
    /// returns the level it starts on (empty: the switch did not go out).
    pub fn set_model(&mut self, id: String) -> String {
        let mut guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_mut() else {
            return String::new();
        };
        let Ok(model) = pi_core::octet::models::resolve(&id) else {
            return String::new();
        };
        if live.handle.set_model(id).is_err() {
            return String::new();
        }
        // octet applies the switch at its next idle point, on the level this
        // model starts on; the UI shows the same pair until the events agree.
        live.model = model;
        live.reasoning = pi_core::octet::session::initial_reasoning(&live.model)
            .provider_value()
            .unwrap_or("off")
            .to_string();
        live.reasoning.clone()
    }

    /// The model the session answers with, as a catalog id.
    pub fn model(&self) -> String {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .map(|live| live.model.spec.id.0.clone())
            .unwrap_or_default()
    }

    /// The thinking level the session is on, as the picker names it.
    pub fn reasoning(&self) -> String {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .map(|live| live.reasoning.clone())
            .unwrap_or_default()
    }

    /// The approval cards octet is waiting on: id, prompt, detail, and which
    /// kind of effect it is.
    pub fn approvals(&self) -> String {
        let guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_ref() else {
            return "[]".to_owned();
        };
        let rows: Vec<serde_json::Value> = live
            .approvals
            .values()
            .map(|request| {
                serde_json::json!({
                    "id": request.id,
                    "prompt": request.confirmation.prompt,
                    "detail": request.confirmation.technical_detail,
                    "kind": format!("{:?}", request.kind()).to_lowercase(),
                })
            })
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// Answers one card: `true` allows that exact effect.
    pub fn respond(&mut self, id: String, approved: bool) -> bool {
        let mut guard = self.inner.lock().unwrap();
        let Some(live) = guard.as_mut() else {
            return false;
        };
        let Some(request) = live.approvals.remove(&id) else {
            return false;
        };
        request.respond(approved);
        true
    }

    /// The file this session writes to.
    #[getter]
    pub fn file(&self) -> String {
        let guard = self.inner.lock().unwrap();
        guard
            .as_ref()
            .map(|live| live.file.display().to_string())
            .unwrap_or_default()
    }
}

/// One octet event, as the transcript reads it.
fn event_json(event: pi_core::octet::OctetEvent) -> serde_json::Value {
    use pi_core::octet::OctetEvent;
    match event {
        OctetEvent::Delta { channel, text } => serde_json::json!({
            "kind": "delta",
            "channel": format!("{channel:?}").to_lowercase(),
            "text": text,
        }),
        OctetEvent::ToolStarted { id, name, args } => serde_json::json!({
            "kind": "tool_started",
            "id": id,
            "name": name,
            "detail": args.to_string(),
        }),
        OctetEvent::ToolFinished {
            id,
            text,
            is_error,
            duration_ms,
        } => serde_json::json!({
            "kind": "tool_finished",
            "id": id,
            "output": text,
            "failed": is_error,
            "duration": duration_ms,
        }),
        OctetEvent::TurnFinished => serde_json::json!({ "kind": "turn_finished" }),
        OctetEvent::Model { id } => serde_json::json!({ "kind": "model", "id": id }),
        OctetEvent::Reasoning(value) => serde_json::json!({ "kind": "reasoning", "value": value }),
        OctetEvent::Failed(error) => serde_json::json!({ "kind": "failed", "text": error }),
        OctetEvent::Approval(request) => serde_json::json!({
            "kind": "approval",
            "id": request.id,
            "prompt": request.confirmation.prompt,
            "detail": request.confirmation.detail,
            "effect": format!("{:?}", request.kind()).to_lowercase(),
        }),
        OctetEvent::Denied { name, code } => serde_json::json!({
            "kind": "denied",
            "name": name,
            "text": code,
        }),
        OctetEvent::TreeMoved { editor_text } => serde_json::json!({
            "kind": "tree_moved",
            "text": editor_text.unwrap_or_default(),
        }),
        OctetEvent::Forked { file, editor_text } => serde_json::json!({
            "kind": "forked",
            "file": file.display().to_string(),
            "text": editor_text.unwrap_or_default(),
        }),
        OctetEvent::Compacted => serde_json::json!({ "kind": "compacted" }),
        OctetEvent::Settled { aborted } => {
            serde_json::json!({ "kind": "settled", "aborted": aborted })
        }
        _ => serde_json::json!({ "kind": "other" }),
    }
}

/// One Markdown block, as the transcript reads it.
fn node_json(node: &pi_core::markdown::Node) -> serde_json::Value {
    use pi_core::markdown::Node;
    match node {
        Node::Paragraph { inline, tight } => serde_json::json!({
            "kind": "paragraph",
            "tight": tight,
            "inline": inline_json(inline),
        }),
        Node::Heading { level, inline } => serde_json::json!({
            "kind": "heading",
            "level": level,
            "inline": inline_json(inline),
        }),
        Node::Code { language, text } => serde_json::json!({
            "kind": "code",
            "language": language,
            "text": text,
        }),
        Node::Rule => serde_json::json!({ "kind": "rule" }),
        Node::Quote(children) => serde_json::json!({
            "kind": "quote",
            "children": children.iter().map(node_json).collect::<Vec<_>>(),
        }),
        Node::List { start, items } => serde_json::json!({
            "kind": "list",
            "start": start,
            "items": items.iter().map(|item| serde_json::json!({
                "task": item.task,
                "children": item.children.iter().map(node_json).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
        Node::Table { rows, header } => serde_json::json!({
            "kind": "table",
            "header": header,
            "rows": rows.iter().map(|row| {
                row.iter().map(inline_json).collect::<Vec<_>>()
            }).collect::<Vec<_>>(),
        }),
    }
}

/// A block's text, with the byte ranges each style covers.
fn inline_json(inline: &pi_core::markdown::Inline) -> serde_json::Value {
    serde_json::json!({
        "text": inline.text,
        "spans": inline.spans.iter().map(|(range, style)| serde_json::json!({
            "start": range.start,
            "end": range.end,
            "bold": style.bold,
            "italic": style.italic,
            "code": style.code,
            "strike": style.strike,
            "link": style.link,
        })).collect::<Vec<_>>(),
    })
}

impl Plugins {
    fn answer(&self, plugin_id: String, id: String, answer: pi_core::plugins::Answer) -> String {
        let mut host = self.host.lock().unwrap();
        match host.answer_prompt(&plugin_id, &id, answer) {
            Ok(()) => String::new(),
            Err(error) => error,
        }
    }
}

/// `#rrggbb` as three channels.
fn parse_hex(text: &str) -> Option<(u8, u8, u8)> {
    let hex = text.trim_start_matches('#');
    if hex.len() < 6 {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some((channel(0)?, channel(2)?, channel(4)?))
}

/// The theme's code colors, as the highlighter wants them.
fn syntax_colors(colors: &str) -> pi_core::highlight::SyntaxColors {
    let parsed: serde_json::Value = serde_json::from_str(colors).unwrap_or(serde_json::Value::Null);
    let rgb = |key: &str, fallback: (u8, u8, u8)| -> (u8, u8, u8) {
        parsed[key].as_str().and_then(parse_hex).unwrap_or(fallback)
    };
    pi_core::highlight::SyntaxColors {
        comment: rgb("comment", (139, 148, 158)),
        keyword: rgb("keyword", (255, 123, 114)),
        string: rgb("string", (165, 214, 255)),
        number: rgb("number", (121, 192, 255)),
        function: rgb("function", (210, 168, 255)),
        r#type: rgb("type", (255, 166, 87)),
        constant: rgb("constant", (121, 192, 255)),
        operator: rgb("operator", (255, 123, 114)),
        punctuation: parsed["punctuation"].as_str().and_then(parse_hex),
        property: rgb("property", (121, 192, 255)),
        tag: rgb("tag", (126, 231, 135)),
        attribute: rgb("attribute", (121, 192, 255)),
    }
}

/// The projects the app knows, from its own state file (the one the gpui build
/// writes), so both front ends see the same sidebar.
fn known_projects() -> Vec<PathBuf> {
    let Some(path) = pi_core::sessions::app_data_directory().map(|dir| dir.join("state.json"))
    else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(state) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    state["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["path"].as_str())
        .map(PathBuf::from)
        .collect()
}

/// Writes the project list back, keeping everything else in the state file.
fn save_projects(projects: &[PathBuf]) -> bool {
    let Some(path) = pi_core::sessions::app_data_directory().map(|dir| dir.join("state.json"))
    else {
        return false;
    };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "{}".to_owned());
    let mut state: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({}));
    state["workspaces"] = serde_json::Value::Array(
        projects
            .iter()
            .map(|project| serde_json::json!({ "path": project.display().to_string() }))
            .collect(),
    );
    std::fs::write(&path, state.to_string()).is_ok()
}

/// The session-link rules the installed plugins declare.
fn plugins_rules() -> Vec<pi_core::session_links::SessionLinkRule> {
    let mut rules = Vec::new();
    for found in pi_core::plugins::discover() {
        if let Ok(manifest) = found.manifest {
            rules.extend(manifest.session_links);
        }
    }
    rules
}

/// A name no other attachment of this run takes: the clock, the process, and
/// a counter, as pi's terminal UI names them.
fn unique_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    format!(
        "{:x}-{:x}-{:x}",
        nanos,
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// The bytes behind a base64 string, as `btoa` writes them (standard alphabet,
/// padding kept). `None` when it is not base64.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    fn value(character: u8) -> Option<u32> {
        Some(match character {
            b'A'..=b'Z' => u32::from(character - b'A'),
            b'a'..=b'z' => u32::from(character - b'a') + 26,
            b'0'..=b'9' => u32::from(character - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    }
    let bytes: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in bytes {
        if byte == b'=' {
            break;
        }
        let value = value(byte)?;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_base64_btoa_writes() {
        assert_eq!(base64_decode("aGk=").unwrap(), b"hi");
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("").unwrap(), Vec::<u8>::new());
        // Whitespace, as a wrapped string carries it, changes nothing.
        assert_eq!(base64_decode("aG Vs\nbG8=").unwrap(), b"hello");
        assert!(base64_decode("not base64!").is_none());
    }

    #[test]
    fn a_pasted_png_keeps_its_bytes_where_pi_puts_them() {
        let path = Backend::attach_image("aGk=".to_owned(), "image/png".to_owned());
        assert!(path.ends_with(".png"), "{path}");
        assert!(path.contains("pi-clipboard-"), "{path}");
        assert_eq!(std::fs::read(&path).unwrap(), b"hi");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bytes_without_a_file_land_under_the_name_they_came_with() {
        let path = Backend::attach_bytes("aGk=".to_owned(), "report.pdf".to_owned());
        assert!(path.ends_with("report.pdf"), "{path}");
        assert!(path.contains("pi-gpui-attachments"), "{path}");
        assert_eq!(std::fs::read(&path).unwrap(), b"hi");
        let _ = std::fs::remove_dir_all(std::path::Path::new(&path).parent().unwrap());
        // A name that is a path is only kept for its last part, never followed.
        let escaped = Backend::attach_bytes("aGk=".to_owned(), "../escape.txt".to_owned());
        assert!(escaped.ends_with("escape.txt"), "{escaped}");
        let _ = std::fs::remove_dir_all(std::path::Path::new(&escaped).parent().unwrap());
    }

    #[test]
    fn a_file_gets_a_short_name_and_points_at_the_original() {
        let directory = std::env::temp_dir().join("pi-gpui-attach-test");
        std::fs::create_dir_all(&directory).unwrap();
        let original = directory.join("notes.txt");
        std::fs::write(&original, b"hello").unwrap();
        let link = Backend::attach_file(original.display().to_string());
        assert!(link.ends_with("notes.txt"), "{link}");
        assert!(link.contains("pi-gpui-attachments"), "{link}");
        assert_eq!(std::fs::read_to_string(&link).unwrap(), "hello");
        let _ = std::fs::remove_dir_all(std::path::Path::new(&link).parent().unwrap());
        let _ = std::fs::remove_dir_all(&directory);
    }
}
