//! The app's Rust: what `App.tsx` imports from `pi-gpui-native`. It is a thin
//! shell over `pi-core`, which holds the octet engine and the session store
//! the desktop app links too, so both front ends read the same files.

use nsh_core::prelude::*;
use std::path::Path;

/// What the nshm exports to TSX.
#[native_module("pi-gpui-native")]
fn native(registry: &mut Registry) {
    registry.module::<Backend>();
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

    /// Every workspace octet has sessions for, newest first: the path, its
    /// name, and how many sessions it holds.
    pub fn workspaces() -> String {
        let root = pi_core::octet::sessions::root();
        let Ok(entries) = std::fs::read_dir(&root) else {
            return "[]".to_owned();
        };
        let mut rows: Vec<serde_json::Value> = entries
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| {
                // The directory name is the workspace key; the sessions in it
                // carry the path they belong to.
                let sessions = pi_core::octet::sessions::list_in(&entry.path());
                let first = sessions.first()?;
                let path = pi_core::octet::sessions::workspace_of(&first.path)?
                    .display()
                    .to_string();
                let name = Path::new(&path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                Some(serde_json::json!({
                    "path": path,
                    "name": name,
                    "sessions": sessions.len(),
                    "updated": first.updated_unix_ms.unwrap_or(0),
                }))
            })
            .collect();
        rows.sort_by_key(|row| {
            std::cmp::Reverse(row["updated"].as_u64().unwrap_or(0))
        });
        serde_json::Value::Array(rows).to_string()
    }

    /// The sessions of a workspace, newest first: id, title, when it was last
    /// written, and how long ago that was.
    pub fn sessions(workspace: String, limit: u32) -> String {
        let sessions = pi_core::sessions::list_for_sidebar(
            Path::new(&workspace),
            limit as usize,
        );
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

    /// The settings file, as the app reads it: the theme, the fonts, and the
    /// sizes. Unreadable values fall back one by one, as the desktop app does.
    pub fn settings() -> String {
        let path = pi_core::sessions::app_data_directory()
            .map(|directory| directory.join("settings.json"));
        let text = path
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        let value: serde_json::Value =
            serde_json::from_str(&pi_core::settings::strip_jsonc(&text))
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
        let parsed: serde_json::Value = serde_json::from_str(&value)
            .unwrap_or(serde_json::Value::String(value));
        let next = pi_core::settings::set_top_level_value(&text, &key, &parsed);
        std::fs::write(&path, next).is_ok()
    }
}
