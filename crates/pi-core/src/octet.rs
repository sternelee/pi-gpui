//! The octet backend: octet's agent loop linked into this process instead of pi
//! spoken to over RPC. See docs/OCTET_BACKEND.md.
//!
//! GPUI keeps the main thread; octet runs on a runtime of its own, and a
//! session's turn reaches the UI as [`OctetEvent`]s over a channel, the shape
//! pi's [`crate::jsonl::JsonlMessage`] stream had.

pub mod bridge;
pub mod credentials;
pub mod custom;
pub mod extensions;
pub mod history;
pub mod models;
pub mod reasoning;
pub mod session;
pub mod sessions;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use futures::StreamExt as _;
use octet_ai::{
    Auth, Capabilities, Endpoint, EndpointId, ModalitySet, Model, ModelId, ModelLimits, ModelSpec,
    Protocol,
};

/// Visibility of an output delta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Text,
    Reasoning,
}

/// The kind of effect an approval covers, so a session can remember "allow
/// every write" without also allowing every shell command.
///
/// octet classifies each effect itself (`ToolEffect::policy_label`) and puts
/// that label in the confirmation's technical detail, which is a stable
/// machine-readable value - unlike the human prompt, which is prose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectKind {
    /// A file in the workspace is created, written or edited.
    WorkspaceMutation,
    /// A process runs, with the workspace as its directory.
    HostProcess,
    /// A command that changes the machine outside the workspace.
    HostMutation,
    /// Anything else octet asks about (a new tool, a new effect type).
    Other,
}

impl EffectKind {
    /// Reads octet's own label out of the technical detail.
    fn from_technical_detail(detail: Option<&str>) -> Self {
        let Some(label) = detail
            .and_then(|text| text.lines().find_map(|line| line.strip_prefix("effect: ")))
        else {
            return Self::Other;
        };
        match label.trim() {
            "workspace_mutation" => Self::WorkspaceMutation,
            "host_process" => Self::HostProcess,
            "host_mutation" => Self::HostMutation,
            _ => Self::Other,
        }
    }

    /// Whether "always allow" may be offered for it.
    ///
    /// `destructive` cannot decide this: octet's approval path sets it to
    /// `true` for every effect, so it says nothing about how far an effect
    /// reaches. The effect's own kind does: work inside the project may be
    /// allowed in bulk, changes outside it and anything unclassified may not.
    pub fn bulk_allowed(self) -> bool {
        matches!(self, Self::WorkspaceMutation | Self::HostProcess)
    }

    /// What an approval card calls it.
    pub fn noun(self) -> &'static str {
        match self {
            Self::WorkspaceMutation => "changes to files in this project",
            Self::HostProcess => "commands",
            Self::HostMutation => "changes outside this project",
            Self::Other => "other actions",
        }
    }
}

/// A tool the policy wants the user to approve, answered exactly once.
#[derive(Clone)]
pub struct ApprovalRequest {
    /// The tool call this belongs to, so the card lands on its row.
    pub id: String,
    pub confirmation: octet_agent::tool::ToolConfirmation,
}

impl ApprovalRequest {
    /// Answers the tool: `true` allows this one exact effect.
    pub fn respond(&self, approved: bool) {
        self.confirmation.respond(approved);
    }

    /// Which kind of effect this card is asking about.
    pub fn kind(&self) -> EffectKind {
        EffectKind::from_technical_detail(self.confirmation.technical_detail.as_deref())
    }
}

impl std::fmt::Debug for ApprovalRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ApprovalRequest")
            .field("id", &self.id)
            .field("prompt", &self.confirmation.prompt)
            .finish_non_exhaustive()
    }
}

/// What a session tells the UI.
#[derive(Debug)]
pub enum OctetEvent {
    Delta {
        channel: Channel,
        text: String,
    },
    ToolStarted {
        id: String,
        name: String,
        args: serde_json::Value,
    },
    ToolFinished {
        id: String,
        text: String,
        is_error: bool,
        duration_ms: u64,
    },
    /// A tool the agent wanted to run was refused by the effect policy; the
    /// approval card that turns these into grants is not built yet.
    Denied {
        name: String,
        code: String,
    },
    /// One assistant turn ended (a steering message may have joined it).
    TurnFinished,
    /// The session's head moved in the tree. `editor_text` is the selected
    /// user message, which goes back into the composer.
    TreeMoved {
        editor_text: Option<String>,
    },
    /// Older history was replaced by a summary octet wrote and stored. The
    /// summary itself is read back from the store with the transcript.
    Compacted,
    /// The session's token totals and the next request's size.
    Usage(history::Totals),
    /// The reasoning level the agent is now using.
    Reasoning(String),
    /// The agent switched to another model; the session is unchanged.
    Model {
        id: String,
    },
    /// A fork was written: a new session file the UI opens, and the user
    /// message the fork cut before (back to the composer).
    Forked {
        file: PathBuf,
        editor_text: Option<String>,
    },
    /// A tool wants this exact effect approved by the user.
    Approval(ApprovalRequest),
    /// The turn ended. `aborted` when the user stopped it.
    Settled {
        aborted: bool,
    },
    Failed(String),
}

/// The octet release this build embeds; keep it in step with the Cargo.toml tag.
pub const VERSION: &str = "0.10.7";

/// One octet runtime for the process: sessions and the debug entry share it.
pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("octet's runtime")
    })
}

/// Where the turn talks to the model. Stage 1 takes an OpenAI-compatible
/// endpoint by hand; octet's own catalog and sign-in replace this in stage 4.
#[derive(Clone, Debug)]
pub struct ModelRoute {
    pub base_url: String,
    pub api_name: String,
    pub display_name: String,
    pub api_key: String,
    pub context_window: u64,
    pub max_output_tokens: u64,
}

/// The route the app runs on, from the environment while the backend is ported:
/// `OCTET_BASE_URL` (ending with `/`), `OCTET_MODEL`, `OCTET_API_KEY`,
/// `OCTET_CONTEXT_WINDOW`, `OCTET_MAX_OUTPUT`.
pub fn model_from_env() -> Result<ModelRoute, String> {
    let base_url = std::env::var("OCTET_BASE_URL")
        .map_err(|_| "set OCTET_BASE_URL, for example http://127.0.0.1:8000/v1/".to_string())?;
    let api_name = std::env::var("OCTET_MODEL")
        .map_err(|_| "set OCTET_MODEL to the provider's model name".to_string())?;
    let number = |name: &str, fallback: u64| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(fallback)
    };
    Ok(ModelRoute {
        base_url,
        display_name: api_name.clone(),
        api_name,
        api_key: std::env::var("OCTET_API_KEY").unwrap_or_else(|_| "none".to_string()),
        context_window: number("OCTET_CONTEXT_WINDOW", 128_000),
        max_output_tokens: number("OCTET_MAX_OUTPUT", 8192),
    })
}

/// Whether the app runs on octet. It always does: octet is the only backend.
pub fn enabled() -> bool {
    !matches!(
        std::env::var("PI_GPUI_BACKEND").as_deref(),
        Ok("pi") | Ok("PI")
    )
}

pub fn build_model(route: &ModelRoute) -> Model {
    Model {
        spec: std::sync::Arc::new(ModelSpec {
            id: ModelId(route.api_name.clone()),
            endpoint: EndpointId("pi-gpui".to_string()),
            api_name: route.api_name.clone(),
            display_name: Some(route.display_name.clone()),
            protocol: Protocol::OpenAiChat,
            capabilities: Capabilities {
                responses_features: Default::default(),
                input_modalities: ModalitySet::none(),
                output_modalities: ModalitySet::none(),
                tools: true,
                parallel_tool_calls: false,
                reasoning: None,
                responses_lite: false,
                agent_delegation: None,
                structured_output: false,
                deferred_tool_loading: false,
            },
            limits: ModelLimits {
                context_window: route.context_window,
                max_output_tokens: route.max_output_tokens,
            },
            pricing: None,
            cache: Default::default(),
            preset: Default::default(),
            context_window_options: None,
        }),
        endpoint: std::sync::Arc::new(Endpoint {
            id: EndpointId("pi-gpui".to_string()),
            // octet requires a trailing slash on the base URL.
            base_url: url::Url::parse(&route.base_url).expect("a base URL ending with a slash"),
            auth: Auth::bearer(route.api_key.clone()),
            default_headers: http::HeaderMap::new(),
            transport: octet_ai::EndpointTransport::Http,
            runtime: Default::default(),
            timeout: Duration::from_secs(600),
        }),
    }
}

/// A session for `workspace`, stored where octet keeps its sessions unless
/// `OCTET_SESSION_FILE` names a file.
pub fn new_session_file(workspace: &std::path::Path) -> PathBuf {
    if let Some(file) = std::env::var_os("OCTET_SESSION_FILE") {
        return PathBuf::from(file);
    }
    fresh_session_file(workspace)
}

/// A path octet has not written yet, for a session the app is creating: a
/// fork, or a new session. `OCTET_SESSION_FILE` is deliberately ignored —
/// it names the one session a test run pins, which is never the new one.
pub fn fresh_session_file(workspace: &std::path::Path) -> PathBuf {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|age| age.as_millis())
        .unwrap_or_default();
    let directory = sessions::workspace_dir(workspace);
    let mut path = directory.join(format!("{millis}-gui.jsonl"));
    // Two forks in the same millisecond would collide; octet refuses an
    // existing file, so step past one.
    let mut suffix = 0;
    while path.exists() {
        suffix += 1;
        path = directory.join(format!("{millis}-gui-{suffix}.jsonl"));
    }
    path
}

/// One turn printed to the terminal: `cargo run --features octet -- --octet-turn "hi"`.
pub fn debug_turn(prompt: String) {
    use std::io::Write as _;

    // A route from the environment for scripted tests, else octet's own
    // default model from its catalog and config.
    let model = match model_from_env() {
        Ok(route) => build_model(&route),
        Err(_) => {
            let id = models::default_model()
                .or_else(|| {
                    models::choices()
                        .ok()?
                        .first()
                        .map(|choice| choice.id.clone())
                })
                .unwrap_or_else(|| {
                    eprintln!("pi-gpui: octet's catalog has no models");
                    std::process::exit(2);
                });
            models::resolve(&id).unwrap_or_else(|error| {
                eprintln!("pi-gpui: {error}");
                std::process::exit(2);
            })
        }
    };
    let workspace = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("."));
    let session_file = new_session_file(&workspace);
    let (handle, mut events) = session::start(session::SessionConfig {
        workspace,
        session_file: session_file.clone(),
        system: "You are octet, a coding agent working in the user's project.".to_string(),
        model,
    });
    if let Err(error) = handle.prompt(prompt) {
        eprintln!("pi-gpui: {error}");
        std::process::exit(1);
    }
    let mut failed = false;
    while let Some(event) = futures::executor::block_on(events.next()) {
        match event {
            OctetEvent::Delta {
                channel: Channel::Text,
                text,
            } => {
                print!("{text}");
                let _ = std::io::stdout().flush();
            }
            OctetEvent::Delta {
                channel: Channel::Reasoning,
                text,
            } => eprint!("{text}"),
            OctetEvent::Denied { name, code } => {
                eprintln!("pi-gpui: tool denied: {name} ({code})")
            }
            OctetEvent::Failed(error) => {
                eprintln!("\npi-gpui: {error}");
                failed = true;
            }
            OctetEvent::Approval(request) => {
                // The debug entry has no one to ask: approving would be a lie.
                eprintln!("pi-gpui: approval needed: {}", request.confirmation.prompt);
                request.respond(false);
            }
            OctetEvent::Settled { .. } => break,
            OctetEvent::ToolStarted { name, .. } => eprintln!("\npi-gpui: tool {name}"),
            OctetEvent::ToolFinished { is_error, .. } if is_error => {
                eprintln!("pi-gpui: tool failed")
            }
            OctetEvent::ToolFinished { .. }
            | OctetEvent::TurnFinished
            | OctetEvent::TreeMoved { .. }
            | OctetEvent::Compacted
            | OctetEvent::Usage(_)
            | OctetEvent::Reasoning(_)
            | OctetEvent::Model { .. }
            | OctetEvent::Forked { .. } => {}
        }
    }
    println!("\npi-gpui: session {}", session_file.display());
    if failed {
        std::process::exit(1);
    }
}

/// Lists this workspace's octet sessions: `--octet-sessions [workspace]`.
pub fn debug_sessions(workspace: PathBuf) {
    let workspace = workspace.canonicalize().unwrap_or(workspace);
    let directory = sessions::workspace_dir(&workspace);
    println!("workspace {}", workspace.display());
    println!("store     {}", directory.display());
    let found = sessions::list(&workspace);
    if found.is_empty() {
        println!("no sessions");
        return;
    }
    for session in found {
        let updated = session
            .updated_unix_ms
            .map(|milliseconds| format!("{milliseconds}"))
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{updated:>14}  {:>3} entries  {}",
            session.entries, session.title
        );
        println!("{:>14}  {}", "", session.path.display());
    }
}

#[cfg(test)]
mod session_file_tests {
    use super::*;

    #[test]
    fn a_fresh_path_ignores_the_pinned_session_and_avoids_existing_files() {
        let workspace = std::env::temp_dir().join(format!(
            "pi-gpui-fresh-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&workspace).unwrap();
        let directory = sessions::workspace_dir(&workspace);
        std::fs::create_dir_all(&directory).unwrap();
        // The pinned file must not be handed out as a new session.
        unsafe { std::env::set_var("OCTET_SESSION_FILE", directory.join("pinned.jsonl")) };
        let first = fresh_session_file(&workspace);
        assert!(!first.to_string_lossy().contains("pinned"));
        // A path already taken gets a suffix instead of colliding.
        std::fs::write(&first, b"").unwrap();
        let second = fresh_session_file(&workspace);
        assert_ne!(first, second);
        assert!(!second.exists());
        unsafe { std::env::remove_var("OCTET_SESSION_FILE") };
        std::fs::remove_dir_all(&workspace).ok();
    }
}

#[cfg(test)]
mod effect_kind_tests {
    use super::EffectKind;

    #[test]
    fn octets_own_labels_are_read_from_the_technical_detail() {
        // The shape octet emits: the label is the first line, followed by the
        // intent digest and the argument projection.
        let detail = |label: &str| {
            format!("effect: {label}\ncomplete intent sha256: abc\nbounded argument projection:\n{{}}")
        };
        assert_eq!(
            EffectKind::from_technical_detail(Some(&detail("workspace_mutation"))),
            EffectKind::WorkspaceMutation
        );
        assert_eq!(
            EffectKind::from_technical_detail(Some(&detail("host_process"))),
            EffectKind::HostProcess
        );
        assert_eq!(
            EffectKind::from_technical_detail(Some(&detail("host_mutation"))),
            EffectKind::HostMutation
        );
    }

    #[test]
    fn an_unknown_or_missing_label_is_other() {
        assert_eq!(EffectKind::from_technical_detail(None), EffectKind::Other);
        assert_eq!(
            EffectKind::from_technical_detail(Some("no label here")),
            EffectKind::Other
        );
        assert_eq!(
            EffectKind::from_technical_detail(Some("effect: network")),
            EffectKind::Other
        );
    }

    #[test]
    fn only_contained_effects_offer_always_allow() {
        // Work inside the project may be allowed in bulk; reaching outside it,
        // or an effect octet has no label for, may not.
        assert!(EffectKind::WorkspaceMutation.bulk_allowed());
        assert!(EffectKind::HostProcess.bulk_allowed());
        assert!(!EffectKind::HostMutation.bulk_allowed());
        assert!(!EffectKind::Other.bulk_allowed());
    }

    #[test]
    fn each_kind_has_a_readable_noun() {
        for kind in [
            EffectKind::WorkspaceMutation,
            EffectKind::HostProcess,
            EffectKind::HostMutation,
            EffectKind::Other,
        ] {
            assert!(!kind.noun().is_empty());
        }
    }

    #[test]
    fn the_prompt_is_never_parsed() {
        // "Write this file?" happens to contain "file"; the label must not
        // depend on prose, which octet is free to reword.
        let prose = "Write this file?\nsome detail";
        assert_eq!(EffectKind::from_technical_detail(Some(prose)), EffectKind::Other);
    }
}
