//! App plugins: what a `plugin.json` declares, and where plugins are found.
//!
//! A plugin is a folder with a manifest and a program. The app starts the
//! program as a separate process and exchanges JSON lines with it over stdio
//! (`crate::jsonl`), so a plugin can be written in any language and cannot
//! crash or block the app. The protocol is in `docs/PLUGINS.md`.

use std::path::{Path, PathBuf};

use futures::StreamExt as _;
use serde_json::Value;

/// The protocol this build speaks. A plugin written for another one is not
/// loaded.
pub const PROTOCOL_VERSION: u64 = 1;

/// One command a plugin adds to the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCommand {
    pub id: String,
    pub plugin_id: String,
    pub title: String,
    /// An icon name the UI knows, or `tool` when the manifest named none.
    pub icon: String,
    pub keybinding: Option<String>,
    /// Shown as a button in the message field.
    pub in_composer: bool,
}

/// A live view a plugin draws inside a tool call's row.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolView {
    pub plugin_id: String,
    pub tool: String,
    pub title: String,
    /// Height over width, so the view keeps its shape.
    pub aspect: f32,
}

/// Where a tool call names another session, so the transcript can open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionLinkRule {
    pub tool: String,
    /// `args.<field>` or `details.<field>`.
    pub field: String,
    pub label: Option<String>,
}

/// A setting a plugin declares, shown on the Settings page.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginSetting {
    /// `<plugin id>.<key>`, the name it has in settings.json.
    pub key: String,
    pub plugin_id: String,
    pub title: String,
    pub description: String,
    pub kind: SettingKind,
    pub default: Value,
}

/// What a setting holds.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingKind {
    Text,
    Number { min: f64, max: f64 },
    Toggle,
    Choice(Vec<String>),
}

/// A manifest, read and checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    /// The folder the manifest sits in.
    pub dir: PathBuf,
    /// The program and its arguments; empty for a plugin that only declares
    /// data.
    pub run: Vec<String>,
    pub commands: Vec<PluginCommand>,
    pub tool_views: Vec<ToolView>,
    /// Tool names whose calls the plugin follows.
    pub tool_events: Vec<String>,
    /// Extension files the app loads into every agent it starts.
    pub pi_extensions: Vec<PathBuf>,
    pub session_links: Vec<SessionLinkRule>,
    /// `"activation": "startup"`: started with the app, not on first use.
    pub startup: bool,
    /// `"permissions": ["sessions"]`.
    pub sessions: bool,
    /// `"permissions": ["app"]`.
    pub app: bool,
    pub settings: Vec<PluginSetting>,
}

/// One plugin folder found on disk, or why it could not be read.
pub struct Found {
    pub dir: PathBuf,
    pub manifest: Result<Manifest, String>,
}

/// Every plugin folder in the places the app looks, in order: the user's own
/// first, then the ones that ship with the app.
pub fn discover() -> Vec<Found> {
    let mut found = Vec::new();
    for directory in directories() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.join("plugin.json").is_file())
            .collect();
        dirs.sort();
        for dir in dirs {
            found.push(Found {
                manifest: parse_manifest(&dir).map_err(|error| format!("{}: {error}", dir.display())),
                dir,
            });
        }
    }
    found
}

/// Where plugins live: the app's data folder, then the ones beside the
/// executable.
pub fn directories() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(data) = crate::sessions::app_data_directory() {
        dirs.push(data.join("plugins"));
    }
    if let Ok(executable) = std::env::current_exe()
        && let Some(contents) = executable.parent().and_then(Path::parent)
    {
        if cfg!(target_os = "macos") {
            let resources = contents.join("Resources/plugins");
            if contents.file_name().is_some_and(|name| name == "Contents") && resources.is_dir() {
                dirs.push(resources);
            }
        } else {
            let share = contents.join("share/pi-gpui/plugins");
            if share.is_dir() {
                dirs.push(share);
            }
        }
    }
    dirs
}

/// Reads and checks one plugin folder's `plugin.json`.
pub fn parse_manifest(directory: &Path) -> Result<Manifest, String> {
    let bytes = std::fs::read(directory.join("plugin.json")).map_err(|error| error.to_string())?;
    let manifest: Value =
        serde_json::from_slice(&bytes).map_err(|error| format!("plugin.json: {error}"))?;

    let id = manifest["id"].as_str().unwrap_or_default();
    if id.is_empty()
        || !id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
    {
        return Err("id: use ASCII letters, digits, - _ .".to_string());
    }
    let protocol = manifest["protocol"].as_u64();
    if protocol != Some(PROTOCOL_VERSION) {
        return Err(format!(
            "written for plugin protocol {}, but this app speaks protocol {PROTOCOL_VERSION}",
            protocol.map_or_else(|| "?".to_string(), |protocol| protocol.to_string())
        ));
    }
    let run: Vec<String> = manifest["run"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part.as_str().map(str::to_string))
        .collect();

    let mut commands = Vec::new();
    for command in manifest["contributes"]["commands"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let command_id = command["id"].as_str().unwrap_or_default();
        if !command_id.starts_with(&format!("{id}.")) {
            return Err(format!(
                "command \"{command_id}\" must start with \"{id}.\""
            ));
        }
        let keybinding = command["keybinding"].as_str().map(str::to_string);
        if let Some(keys) = &keybinding {
            check_keybinding(keys)?;
        }
        commands.push(PluginCommand {
            id: command_id.to_string(),
            plugin_id: id.to_string(),
            title: command["title"].as_str().unwrap_or(command_id).to_string(),
            icon: command["icon"].as_str().unwrap_or("tool").to_string(),
            keybinding,
            in_composer: command["placement"]
                .as_array()
                .is_some_and(|places| places.iter().any(|place| place == "composer")),
        });
    }

    let mut tool_views = Vec::new();
    for view in manifest["contributes"]["toolViews"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(tool) = view["tool"].as_str().filter(|tool| !tool.is_empty()) else {
            return Err("toolViews: each view needs a \"tool\"".to_string());
        };
        let width = view["width"].as_f64().unwrap_or(640.).max(1.);
        let height = view["height"].as_f64().unwrap_or(400.).max(1.);
        tool_views.push(ToolView {
            plugin_id: id.to_string(),
            tool: tool.to_string(),
            title: view["title"].as_str().unwrap_or(tool).to_string(),
            aspect: (height / width) as f32,
        });
    }

    let tool_events: Vec<String> = manifest["contributes"]["toolEvents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|tool| !tool.is_empty())
        .map(str::to_string)
        .collect();

    let mut pi_extensions = Vec::new();
    for extension in manifest["contributes"]["piExtensions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let path = directory.join(extension);
        if !path.is_file() {
            return Err(format!("piExtensions: no such file {extension}"));
        }
        pi_extensions.push(path);
    }

    let mut session_links = Vec::new();
    for link in manifest["contributes"]["sessionLinks"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let tool = link["tool"].as_str().filter(|tool| !tool.is_empty());
        let field = link["field"]
            .as_str()
            .filter(|field| field.starts_with("args.") || field.starts_with("details."));
        let (Some(tool), Some(field)) = (tool, field) else {
            return Err(
                "sessionLinks: each link needs a \"tool\" and a \"field\" starting with \"args.\" or \"details.\""
                    .to_string(),
            );
        };
        session_links.push(SessionLinkRule {
            tool: tool.to_string(),
            field: field.to_string(),
            label: link["label"].as_str().map(str::to_string),
        });
    }

    let startup = match manifest["activation"].as_str() {
        None | Some("lazy") => false,
        Some("startup") => true,
        Some(other) => return Err(format!("activation: unknown value \"{other}\"")),
    };
    let permitted = |name: &str| {
        manifest["permissions"]
            .as_array()
            .is_some_and(|permissions| permissions.iter().any(|permission| permission == name))
    };
    let sessions = permitted("sessions");
    let app = permitted("app");
    // A plugin that only declares data (session links, settings) needs no program.
    if run.is_empty()
        && (!commands.is_empty()
            || !tool_views.is_empty()
            || !tool_events.is_empty()
            || startup
            || sessions
            || app)
    {
        return Err("run: a program to start is required".to_string());
    }

    let settings = parse_settings(&manifest, id)?;

    Ok(Manifest {
        id: id.to_string(),
        name: manifest["name"].as_str().unwrap_or(id).to_string(),
        dir: directory.to_path_buf(),
        run,
        commands,
        tool_views,
        tool_events,
        pi_extensions,
        session_links,
        startup,
        sessions,
        app,
        settings,
    })
}

/// The settings a plugin declares, in manifest order.
fn parse_settings(manifest: &Value, plugin_id: &str) -> Result<Vec<PluginSetting>, String> {
    let mut settings = Vec::new();
    for setting in manifest["contributes"]["settings"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let key = setting["key"].as_str().unwrap_or_default();
        if key.is_empty()
            || !key
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
        {
            return Err("settings: key: use ASCII letters, digits, - _ .".to_string());
        }
        let kind = match setting["type"].as_str().unwrap_or("text") {
            "text" => SettingKind::Text,
            "number" => SettingKind::Number {
                min: setting["min"].as_f64().unwrap_or(0.),
                max: setting["max"].as_f64().unwrap_or(f64::MAX),
            },
            "toggle" | "boolean" => SettingKind::Toggle,
            "choice" | "select" => SettingKind::Choice(
                setting["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
            ),
            other => return Err(format!("settings: unknown type \"{other}\"")),
        };
        settings.push(PluginSetting {
            key: format!("{plugin_id}.{key}"),
            plugin_id: plugin_id.to_string(),
            title: setting["title"].as_str().unwrap_or(key).to_string(),
            description: setting["description"].as_str().unwrap_or_default().to_string(),
            kind,
            default: setting["default"].clone(),
        });
    }
    Ok(settings)
}

/// A keybinding is a list of keystrokes, each `modifier+...key`. Only the
/// shape is checked here: the host's own rules are the UI's.
fn check_keybinding(keys: &str) -> Result<(), String> {
    for keystroke in keys.split_whitespace() {
        let valid = keystroke
            .split('+')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_/.,[]=;'`".contains(c)));
        if !valid {
            return Err(format!("invalid keybinding \"{keys}\""));
        }
    }
    Ok(())
}

/// A question a plugin asked inside a tool call.
#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub plugin_id: String,
    pub id: String,
    /// The tool call the question belongs to, so it can sit in that row.
    pub call_id: String,
    pub title: String,
    pub description: Option<String>,
    pub placeholder: String,
    pub submit_label: String,
    /// Typed text is shown as dots and never copied.
    pub secret: bool,
    /// The questions of a `prompt.form`; `None` for a text field.
    pub form: Option<crate::plugin_form::PromptForm>,
}

/// How a prompt ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The text of a `prompt.input`.
    Text(String),
    /// The `answers` of a `prompt.form`.
    Form(Value),
    /// No answer. `answers` is what a form had so far; `closed` tells the
    /// plugin nobody waits for an answer anymore (the tool call ended).
    Cancelled {
        answers: Option<Value>,
        closed: bool,
    },
}

/// A running plugin process, or why it is not running.
enum State {
    Stopped,
    Starting,
    Running {
        process: crate::jsonl::JsonlProcess,
        events: futures::channel::mpsc::Receiver<crate::jsonl::JsonlMessage>,
    },
}

/// A plugin the app knows about: its manifest and, once used, its process.
struct Loaded {
    manifest: Manifest,
    state: State,
    /// Messages for the plugin while its process is starting.
    pending: Vec<Value>,
}

/// The plugins the app has found, and the ones it has started.
///
/// A plugin starts on first use and keeps running until the host is dropped,
/// which closes its stdin and asks it to exit. Nothing here blocks: the
/// process's own threads deliver its messages, and `drain` reads them.
pub struct Host {
    plugins: Vec<Loaded>,
    /// Manifests that could not be read, with the reason.
    errors: Vec<String>,
    /// Questions plugins are waiting on, oldest first.
    prompts: Vec<Prompt>,
}

/// What a plugin said, as the UI reads it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A message the plugin sent, unchanged.
    Record { plugin_id: String, message: Value },
    /// A line that was not JSON.
    Malformed { plugin_id: String, line: String },
    /// The process ended.
    Exited {
        plugin_id: String,
        status: Option<i32>,
        stderr_tail: String,
    },
}

impl Host {
    /// Reads every manifest, without starting anything.
    pub fn discover() -> Self {
        let mut plugins = Vec::new();
        let mut errors = Vec::new();
        for found in discover() {
            match found.manifest {
                Ok(manifest) => plugins.push(Loaded {
                    manifest,
                    state: State::Stopped,
                    pending: Vec::new(),
                }),
                Err(error) => errors.push(error),
            }
        }
        Host {
            plugins,
            errors,
            prompts: Vec::new(),
        }
    }

    /// The manifests that could not be read.
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// Every command the plugins declare, whether or not they are running.
    pub fn commands(&self) -> Vec<PluginCommand> {
        self.plugins
            .iter()
            .flat_map(|plugin| plugin.manifest.commands.iter().cloned())
            .collect()
    }

    /// Every setting the plugins declare.
    pub fn settings(&self) -> Vec<PluginSetting> {
        self.plugins
            .iter()
            .flat_map(|plugin| plugin.manifest.settings.iter().cloned())
            .collect()
    }

    /// The plugins that want to start with the app.
    pub fn startup_plugins(&self) -> Vec<String> {
        self.plugins
            .iter()
            .filter(|plugin| plugin.manifest.startup)
            .map(|plugin| plugin.manifest.id.clone())
            .collect()
    }

    /// The extension files every agent should load.
    pub fn pi_extensions(&self) -> Vec<PathBuf> {
        self.plugins
            .iter()
            .flat_map(|plugin| plugin.manifest.pi_extensions.iter().cloned())
            .collect()
    }

    /// Sends `message` to a plugin, starting it first if it is not running.
    pub fn send(&mut self, plugin_id: &str, message: Value) -> Result<(), String> {
        let Some(plugin) = self
            .plugins
            .iter_mut()
            .find(|plugin| plugin.manifest.id == plugin_id)
        else {
            return Err(format!("no plugin \"{plugin_id}\""));
        };
        match &mut plugin.state {
            State::Running { process, .. } => {
                process.send(message).map_err(|error| error.to_string())
            }
            State::Starting => {
                plugin.pending.push(message);
                Ok(())
            }
            State::Stopped => {
                plugin.pending.push(message);
                start(plugin)
            }
        }
    }

    /// Runs a command a plugin declared.
    pub fn run_command(
        &mut self,
        command: &str,
        workspace: Option<String>,
        session: Option<String>,
    ) -> Result<(), String> {
        let Some(plugin_id) = self
            .plugins
            .iter()
            .find(|plugin| {
                plugin
                    .manifest
                    .commands
                    .iter()
                    .any(|candidate| candidate.id == command)
            })
            .map(|plugin| plugin.manifest.id.clone())
        else {
            return Err(format!("no plugin declares \"{command}\""));
        };
        self.send(
            &plugin_id,
            serde_json::json!({
                "method": "command.run",
                "params": { "command": command, "workspace": workspace, "session": session },
            }),
        )
    }

    /// Starts every plugin that asked to start with the app.
    pub fn start_startup_plugins(&mut self) {
        for plugin in &mut self.plugins {
            if plugin.manifest.startup && matches!(plugin.state, State::Stopped) {
                let _ = start(plugin);
            }
        }
    }

    /// The questions plugins are waiting on, oldest first.
    pub fn prompts(&self) -> &[Prompt] {
        &self.prompts
    }

    /// Answers one question and tells the plugin. The answer goes only to the
    /// plugin: a secret typed here never reaches the transcript.
    pub fn answer_prompt(&mut self, plugin_id: &str, id: &str, answer: Answer) -> Result<(), String> {
        let Some(position) = self
            .prompts
            .iter()
            .position(|prompt| prompt.plugin_id == plugin_id && prompt.id == id)
        else {
            return Err(format!("no open prompt \"{id}\" from \"{plugin_id}\""));
        };
        let prompt = self.prompts.remove(position);
        let params = match answer {
            Answer::Text(value) => serde_json::json!({ "id": prompt.id, "value": value }),
            Answer::Form(answers) => serde_json::json!({ "id": prompt.id, "answers": answers }),
            Answer::Cancelled { answers, closed } => {
                let mut params =
                    serde_json::json!({ "id": prompt.id, "cancelled": true, "closed": closed });
                if let Some(answers) = answers {
                    params["answers"] = answers;
                }
                params
            }
        };
        self.send(
            &prompt.plugin_id,
            serde_json::json!({ "method": "prompt.result", "params": params }),
        )
    }

    /// A tool call ended: its questions have nobody to answer anymore.
    pub fn close_prompts_for_call(&mut self, call_id: &str) {
        let open: Vec<(String, String)> = self
            .prompts
            .iter()
            .filter(|prompt| prompt.call_id == call_id)
            .map(|prompt| (prompt.plugin_id.clone(), prompt.id.clone()))
            .collect();
        for (plugin_id, id) in open {
            let _ = self.answer_prompt(
                &plugin_id,
                &id,
                Answer::Cancelled {
                    answers: None,
                    closed: true,
                },
            );
        }
    }

    /// Reads a `prompt.input` or `prompt.form` a plugin sent.
    fn open_prompt(&mut self, plugin_id: &str, params: &Value, is_form: bool) {
        let text = |key: &str| {
            params[key]
                .as_str()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        let (Some(id), Some(call_id)) = (text("id"), text("callId")) else {
            return;
        };
        let form = match is_form
            .then(|| crate::plugin_form::PromptForm::parse(params))
            .transpose()
        {
            Ok(form) => form,
            Err(error) => {
                // The plugin's tool is waiting: tell it the form will not show.
                let _ = self.send(
                    plugin_id,
                    serde_json::json!({
                        "method": "prompt.result",
                        "params": { "id": id, "cancelled": true, "error": error },
                    }),
                );
                return;
            }
        };
        let secret = !is_form && params["secret"].as_bool().unwrap_or(false);
        let prompt = Prompt {
            plugin_id: plugin_id.to_string(),
            title: text("title").unwrap_or_else(|| {
                if is_form {
                    String::new()
                } else {
                    "Input".to_string()
                }
            }),
            description: text("description"),
            placeholder: text("placeholder").unwrap_or_else(|| {
                if secret {
                    "Paste or type the value".to_string()
                } else {
                    "Type your answer".to_string()
                }
            }),
            submit_label: text("submitLabel").unwrap_or_else(|| "Submit".to_string()),
            secret,
            form,
            id,
            call_id,
        };
        match self
            .prompts
            .iter_mut()
            .find(|open| open.plugin_id == plugin_id && open.id == prompt.id)
        {
            Some(open) => *open = prompt,
            None => self.prompts.push(prompt),
        }
    }

    /// The messages that arrived since the last call.
    pub fn drain(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        for plugin in &mut self.plugins {
            let State::Running { events: receiver, .. } = &mut plugin.state else {
                continue;
            };
            let id = plugin.manifest.id.clone();
            while let Ok(message) = receiver.try_next() {
                match message {
                    Some(crate::jsonl::JsonlMessage::Record(record)) => {
                        events.push(Event::Record {
                            plugin_id: id.clone(),
                            message: record,
                        });
                    }
                    Some(crate::jsonl::JsonlMessage::Malformed(line)) => {
                        events.push(Event::Malformed {
                            plugin_id: id.clone(),
                            line,
                        });
                    }
                    Some(crate::jsonl::JsonlMessage::Exited { status, stderr_tail }) => {
                        events.push(Event::Exited {
                            plugin_id: id.clone(),
                            status: status.and_then(|status| status.code()),
                            stderr_tail,
                        });
                        plugin.state = State::Stopped;
                        break;
                    }
                    None => break,
                }
            }
        }
        // A prompt is the host's to track: the UI draws what `prompts()`
        // returns, not the raw message.
        events.retain(|event| {
            let Event::Record { plugin_id, message } = event else {
                return true;
            };
            match message["method"].as_str() {
                Some("prompt.input") => {
                    self.open_prompt(plugin_id, &message["params"], false);
                    false
                }
                Some("prompt.form") => {
                    self.open_prompt(plugin_id, &message["params"], true);
                    false
                }
                Some("prompt.close") => {
                    let id = message["params"]["id"].as_str().unwrap_or_default();
                    self.prompts
                        .retain(|prompt| !(prompt.plugin_id == *plugin_id && prompt.id == id));
                    false
                }
                _ => true,
            }
        });
        events
    }
}

/// Starts one plugin's process and flushes what it was sent meanwhile.
fn start(plugin: &mut Loaded) -> Result<(), String> {
    if plugin.manifest.run.is_empty() {
        return Err(format!(
            "plugin \"{}\" declares no program to run",
            plugin.manifest.id
        ));
    }
    let mut command = std::process::Command::new(&plugin.manifest.run[0]);
    command
        .args(&plugin.manifest.run[1..])
        .current_dir(&plugin.manifest.dir);
    let (process, events) = crate::jsonl::JsonlProcess::spawn(&mut command)
        .map_err(|error| format!("could not start {}: {error}", plugin.manifest.run[0]))?;
    let pending = std::mem::take(&mut plugin.pending);
    plugin.state = State::Running { process, events };
    if let State::Running { process, .. } = &mut plugin.state {
        for message in pending {
            process.send(message).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}
