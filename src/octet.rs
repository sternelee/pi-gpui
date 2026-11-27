//! The octet backend, in progress: octet's agent loop linked into this process
//! instead of pi spoken to over RPC. See docs/OCTET_BACKEND.md.
//!
//! GPUI keeps the main thread; octet runs on its own tokio runtime, and turns
//! reach the UI as [`OctetEvent`]s over a bounded channel, the same shape as
//! pi's [`crate::jsonl::JsonlMessage`] stream.

pub mod sessions;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use octet_agent::{
    Agent, AgentConfig, AgentEvent, CoreTools, EffectBroker, EffectPolicy, ExtensionHost,
    FinishReason, OutputChannel, SandboxConfig, Session,
};
use octet_ai::{
    AiClient, Auth, Capabilities, Endpoint, EndpointId, ModalitySet, Model, ModelId, ModelLimits,
    ModelSpec, Protocol, ReasoningConfig,
};

/// Visibility of an output delta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Text,
    Reasoning,
}

/// What a turn tells the UI.
#[derive(Debug)]
pub enum OctetEvent {
    Delta {
        channel: Channel,
        text: String,
    },
    /// A tool the agent wanted to run was refused by the effect policy: the
    /// transcript shows this until the approval card exists (stage 4).
    Denied(String),
    Finished,
    Failed(String),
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

/// One turn to run.
#[derive(Clone, Debug)]
pub struct TurnRequest {
    pub workspace: PathBuf,
    pub session_file: PathBuf,
    pub system: String,
    pub prompt: String,
    pub model: ModelRoute,
}

/// octet's runtime and the agent it runs turns on.
pub struct OctetBackend {
    runtime: tokio::runtime::Runtime,
}

impl OctetBackend {
    pub fn new() -> std::io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        Ok(Self { runtime })
    }

    /// Runs `request` to completion on the octet runtime, reporting each event
    /// as it arrives. Dropping the receiver does not stop the turn.
    pub fn start_turn(&self, request: TurnRequest) -> mpsc::Receiver<OctetEvent> {
        let (mut sender, receiver) = mpsc::channel(EVENT_QUEUE_CAPACITY);
        self.runtime.spawn(async move {
            let mut report = |event: OctetEvent| sender.try_send(event).is_ok();
            if let Err(error) = run_turn(request, &mut report).await {
                report(OctetEvent::Failed(error));
            }
        });
        receiver
    }
}

/// Capacity of the turn → UI queue. octet itself buffers provider deltas, so a
/// slow frame drops progress messages rather than growing without bound.
const EVENT_QUEUE_CAPACITY: usize = 1024;

fn build_model(route: &ModelRoute) -> Model {
    Model {
        spec: Arc::new(ModelSpec {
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
        endpoint: Arc::new(Endpoint {
            id: EndpointId("pi-gpui".to_string()),
            base_url: url::Url::parse(&route.base_url).expect("a base URL ending with a slash"),
            auth: Auth::bearer(route.api_key.clone()),
            default_headers: http::HeaderMap::new(),
            transport: octet_ai::EndpointTransport::Http,
            runtime: Default::default(),
            timeout: Duration::from_secs(600),
        }),
    }
}

async fn run_turn(
    request: TurnRequest,
    report: &mut impl FnMut(OctetEvent) -> bool,
) -> Result<(), String> {
    if let Some(parent) = request.session_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let session = Session::create(&request.session_file)
        .map_err(|error| format!("could not open {}: {error}", request.session_file.display()))?;
    let mut extensions = ExtensionHost::new();
    extensions.load(&CoreTools);
    let mut sandbox = SandboxConfig::new(&request.workspace);
    sandbox.allow_edit = true;
    sandbox.allow_write = true;
    sandbox.allow_shell = true;
    sandbox.allow_process = true;
    let mut agent = Agent::new(AgentConfig {
        client: AiClient::new(),
        model: build_model(&request.model),
        session,
        system: request.system,
        sandbox,
        // The approval card that turns these into grants is stage 4; until it
        // exists, mutations and shell calls are refused instead of allowed.
        effect_broker: EffectBroker::new(EffectPolicy::Controlled),
        extensions,
        max_turns: None,
        reasoning: ReasoningConfig::Off,
        reasoning_mode: octet_ai::ReasoningMode::Standard,
        cache_retention: octet_ai::CacheRetention::Short,
        session_id: None,
    })
    .map_err(|error| format!("could not start the agent: {error}"))?;

    let mut run = agent
        .prompt(request.prompt)
        .await
        .map_err(|error| format!("could not start the turn: {error}"))?;
    while let Some(event) = run.next().await {
        match event {
            AgentEvent::OutputDelta { channel, text } => {
                let channel = match channel {
                    OutputChannel::Text => Channel::Text,
                    OutputChannel::Reasoning => Channel::Reasoning,
                };
                report(OctetEvent::Delta { channel, text });
            }
            AgentEvent::ToolPolicyDecision { name, decision, .. } if !decision.allowed => {
                let code = decision
                    .denial_code
                    .map(|code| format!(" ({code:?})"))
                    .unwrap_or_default();
                report(OctetEvent::Denied(format!("{name}{code}")));
            }
            AgentEvent::RunFinished { reason, .. } => {
                return match reason {
                    FinishReason::Failed(error) => Err(format!("the turn failed: {error}")),
                    FinishReason::Completed | FinishReason::Aborted | FinishReason::MaxTurns => {
                        report(OctetEvent::Finished);
                        Ok(())
                    }
                };
            }
            _ => {}
        }
    }
    report(OctetEvent::Finished);
    Ok(())
}

/// One turn printed to the terminal: `cargo run --features octet -- --octet-turn "hi"`.
///
/// Reads its route from the environment so the check needs no settings file:
/// `OCTET_BASE_URL` (ending with `/`), `OCTET_MODEL`, `OCTET_API_KEY`,
/// `OCTET_CONTEXT_WINDOW`, `OCTET_MAX_OUTPUT`, `OCTET_SESSION_FILE`.
pub fn debug_turn(prompt: String) {
    use std::io::Write as _;

    let base_url = std::env::var("OCTET_BASE_URL").unwrap_or_else(|_| {
        eprintln!("pi-gpui: set OCTET_BASE_URL, for example http://127.0.0.1:8000/v1/");
        std::process::exit(2);
    });
    let api_name = std::env::var("OCTET_MODEL").unwrap_or_else(|_| {
        eprintln!("pi-gpui: set OCTET_MODEL to the provider's model name");
        std::process::exit(2);
    });
    let number = |name: &str, fallback: u64| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(fallback)
    };
    let route = ModelRoute {
        base_url,
        api_name: api_name.clone(),
        display_name: api_name,
        api_key: std::env::var("OCTET_API_KEY").unwrap_or_else(|_| "none".to_string()),
        context_window: number("OCTET_CONTEXT_WINDOW", 128_000),
        max_output_tokens: number("OCTET_MAX_OUTPUT", 8192),
    };
    let workspace = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("."));
    // Default into octet's own store, where `--octet-sessions` and the sidebar
    // look, with the timestamped name octet gives new sessions.
    let session_file = std::env::var("OCTET_SESSION_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let millis = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|age| age.as_millis())
                .unwrap_or_default();
            sessions::workspace_dir(&workspace).join(format!("{millis}-octet-turn.jsonl"))
        });
    let backend = match OctetBackend::new() {
        Ok(backend) => backend,
        Err(error) => {
            eprintln!("pi-gpui: could not start octet's runtime: {error}");
            std::process::exit(1);
        }
    };
    let mut events = backend.start_turn(TurnRequest {
        workspace,
        session_file: session_file.clone(),
        system: "You are octet, a coding agent working in the user's project.".to_string(),
        prompt,
        model: route,
    });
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
            OctetEvent::Denied(tool) => eprintln!("pi-gpui: tool denied: {tool}"),
            OctetEvent::Finished => break,
            OctetEvent::Failed(error) => {
                eprintln!("\npi-gpui: {error}");
                failed = true;
                break;
            }
        }
    }
    println!("\npi-gpui: session {}", session_file.display());
    if failed {
        std::process::exit(1);
    }
}

/// Lists this workspace's octet sessions: `--octet-sessions [workspace]`.
/// The sidebar will read the same [`sessions::list`].
pub fn debug_sessions(workspace: PathBuf) {
    let workspace = workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.clone());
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
