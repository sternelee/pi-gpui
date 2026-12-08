//! One long-lived octet session: the agent, its turn loop and cancellation.
//!
//! The UI holds a [`SessionHandle`] and reads [`OctetEvent`]s; the agent lives
//! on octet's runtime and is only touched from there.

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use octet_agent::{
    Agent, AgentConfig, AgentEvent, CoreTools, EffectBroker, EffectPolicy, ExtensionHost,
    FinishReason, OutputChannel, SandboxConfig, Session, ToolProgress,
};

use super::{ApprovalRequest, Channel, OctetEvent};

/// What the UI asks the session to do.
enum Command {
    Prompt(String),
    /// Injected into the running turn at its next safe point.
    Steer(String),
    Cancel,
    /// Moves the session's head to a stored entry, optionally summarizing the
    /// branch being left.
    Navigate { id: String, summarize: bool },
    /// Replaces the older history with a summary octet writes.
    Compact { instructions: Option<String> },
    /// Changes the reasoning level of the running agent.
    Reason(String),
    /// Switches the model the next request goes to, keeping the session.
    Model(String),
    /// Copies the branch up to an entry (`None`: the whole session) into a
    /// new session file, which the UI then opens.
    Fork {
        checkpoint: Option<String>,
        /// The user message the fork cuts before, returned to the composer.
        editor: Option<String>,
        to: std::path::PathBuf,
    },
    /// Reports the usage totals and the next request's size.
    Usage,
}

/// A handle to a running octet session. Cloning is cheap; dropping the last
/// clone ends the session after its current turn.
#[derive(Clone)]
pub struct SessionHandle {
    commands: UnboundedSender<Command>,
}

impl SessionHandle {
    pub fn prompt(&self, text: impl Into<String>) -> Result<(), String> {
        self.send(Command::Prompt(text.into()))
    }

    pub fn steer(&self, text: impl Into<String>) -> Result<(), String> {
        self.send(Command::Steer(text.into()))
    }

    /// Stops the running turn. Dropping the run is octet's settle-on-drop path:
    /// the session is paired and durably settled, as with an abort.
    pub fn cancel(&self) -> Result<(), String> {
        self.send(Command::Cancel)
    }

    /// Moves the head to `id`; a user message there returns to the composer.
    pub fn navigate(&self, id: impl Into<String>, summarize: bool) -> Result<(), String> {
        self.send(Command::Navigate {
            id: id.into(),
            summarize,
        })
    }

    /// Compacts the session's history into a summary, as `/compact` does.
    pub fn compact(&self, instructions: Option<String>) -> Result<(), String> {
        self.send(Command::Compact { instructions })
    }

    /// Asks for the usage totals and the size of the next request, for the
    /// context ring and `/session`.
    pub fn report_usage(&self) -> Result<(), String> {
        self.send(Command::Usage)
    }

    /// Sets the reasoning level the agent sends with each request.
    pub fn set_reasoning(&self, value: impl Into<String>) -> Result<(), String> {
        self.send(Command::Reason(value.into()))
    }

    /// Switches to another catalog model between runs. octet keeps the
    /// session, its tools and its history; only the route changes.
    pub fn set_model(&self, id: impl Into<String>) -> Result<(), String> {
        self.send(Command::Model(id.into()))
    }

    /// Copies the branch ending at `checkpoint` (the whole session when
    /// `None`) into `to`. The file is octet's, so the UI opens it as a
    /// session like any other. `editor` is the user message the fork cuts
    /// before, which goes back into the composer.
    pub fn fork_to(
        &self,
        checkpoint: Option<String>,
        editor: Option<String>,
        to: std::path::PathBuf,
    ) -> Result<(), String> {
        self.send(Command::Fork {
            checkpoint,
            editor,
            to,
        })
    }

    fn send(&self, command: Command) -> Result<(), String> {
        self.commands
            .unbounded_send(command)
            .map_err(|_| "octet is not connected".to_string())
    }
}

/// Everything the session needs to start.
pub struct SessionConfig {
    pub workspace: std::path::PathBuf,
    pub session_file: std::path::PathBuf,
    pub system: String,
    pub model: octet_ai::Model,
}

/// Starts a session on the current octet runtime and returns its handle with
/// the event stream the UI reads.
pub fn start(config: SessionConfig) -> (SessionHandle, UnboundedReceiver<OctetEvent>) {
    let (command_sender, mut commands) = unbounded();
    let (event_sender, events) = unbounded();
    let runtime = super::runtime();
    runtime.spawn(async move {
        let mut events = event_sender;
        let report = |events: &mut UnboundedSender<OctetEvent>, event: OctetEvent| {
            let _ = events.unbounded_send(event);
        };
        let mut agent = match build_agent(&config) {
            Ok(agent) => agent,
            Err(error) => {
                report(&mut events, OctetEvent::Failed(error));
                return;
            }
        };
        eprintln!(
            "pi-gpui: started octet in {} ({})",
            config.workspace.display(),
            config.session_file.display()
        );
        // A reasoning level or model picked while a turn runs is applied when
        // it ends: octet changes either between runs.
        let mut pending_reasoning: Option<String> = None;
        let mut pending_model: Option<String> = None;
        let mut config = config;
        while let Some(command) = commands.next().await {
            let prompt = match command {
                Command::Prompt(prompt) => prompt,
                // Nothing is running to steer: treat it as the next prompt.
                Command::Steer(prompt) => prompt,
                // Nothing is running: a cancel is a no-op.
                Command::Cancel => continue,
                Command::Usage => {
                    let breakdown = agent.request_context_breakdown().ok();
                    let usage = super::history::usage_with_context(
                        agent.session(),
                        breakdown.as_ref(),
                    );
                    report(&mut events, OctetEvent::Usage(usage));
                    continue;
                }
                Command::Reason(value) => {
                    match agent.set_reasoning(crate::octet::reasoning::config(&value)) {
                        Ok(()) => report(&mut events, OctetEvent::Reasoning(value)),
                        Err(error) => report(
                            &mut events,
                            OctetEvent::Failed(format!("could not set the thinking level: {error}")),
                        ),
                    }
                    continue;
                }
                Command::Model(id) => {
                    match select_model(&mut agent, &mut config, &id) {
                        Ok(()) => {
                            // The new model may accept other levels than the
                            // old one, so the level it starts on goes out too.
                            report(
                                &mut events,
                                OctetEvent::Reasoning(reasoning_value(&agent)),
                            );
                            report(&mut events, OctetEvent::Model { id });
                        }
                        Err(error) => report(
                            &mut events,
                            OctetEvent::Failed(format!("could not switch model: {error}")),
                        ),
                    }
                    continue;
                }
                Command::Fork {
                    checkpoint,
                    editor,
                    to,
                } => {
                    // `fork_to` copies the chain ending at the checkpoint;
                    // `None` there means an empty session, not "the head", so
                    // a clone has to name the head explicitly.
                    let checkpoint = match checkpoint {
                        Some(id) => Some(octet_agent::EntryId(id)),
                        None => agent.session().head(),
                    };
                    let result = agent
                        .session()
                        .fork_to(to.clone(), checkpoint.as_ref());
                    match result {
                        Ok(_) => report(
                            &mut events,
                            OctetEvent::Forked {
                                file: to,
                                editor_text: editor,
                            },
                        ),
                        Err(error) => report(
                            &mut events,
                            OctetEvent::Failed(format!("could not fork: {error}")),
                        ),
                    }
                    continue;
                }
                Command::Compact { instructions } => {
                    let result = agent
                        .compact_session_with_instructions(
                            instructions.as_deref(),
                            octet_agent::CancellationToken::default(),
                            |_| {},
                        )
                        .await;
                    match result {
                        Ok(_) => report(&mut events, OctetEvent::Compacted),
                        Err(error) => report(
                            &mut events,
                            OctetEvent::Failed(format!("could not compact: {error}")),
                        ),
                    }
                    continue;
                }
                Command::Navigate { id, summarize } => {
                    let result = agent
                        .navigate_session_tree_with_summary(
                            octet_agent::EntryId(id),
                            summarize,
                            None,
                            octet_agent::CancellationToken::default(),
                            |_| {},
                        )
                        .await;
                    match result {
                        Ok(navigation) => report(
                            &mut events,
                            OctetEvent::TreeMoved {
                                editor_text: navigation.editor_text,
                            },
                        ),
                        Err(error) => report(
                            &mut events,
                            OctetEvent::Failed(format!("could not move in the tree: {error}")),
                        ),
                    }
                    continue;
                }
            };
            let mut run = match agent.prompt(prompt).await {
                Ok(run) => run,
                Err(error) => {
                    report(&mut events, OctetEvent::Failed(format!("{error}")));
                    report(&mut events, OctetEvent::Settled { aborted: false });
                    continue;
                }
            };
            // Steering goes through this clone for as long as the run lives.
            let control = run.control();
            let mut aborted = false;
            let reason = loop {
                tokio::select! {
                    event = run.next() => match event {
                        None => break None,
                        Some(event) => {
                            if let AgentEvent::RunFinished { reason, .. } = &event {
                                // `FinishReason::Failed` is octet's only
                                // asynchronous error channel: the message has
                                // to reach the UI, or a failed turn looks
                                // like a run that merely stopped.
                                if let FinishReason::Failed(error) = reason {
                                    report(
                                        &mut events,
                                        OctetEvent::Failed(format!("{error}")),
                                    );
                                }
                                break Some(reason_kind(reason));
                            }
                            for event in translate(event) {
                                report(&mut events, event);
                            }
                        }
                    },
                    command = commands.next() => match command {
                        // Cancelling drops the run, which settles the session.
                        Some(Command::Cancel) => {
                            aborted = true;
                            break None;
                        }
                        None => {
                            aborted = true;
                            break None;
                        }
                        // octet queues it and hands it to the model at its next
                        // safe point; a prompt while running steers the same way.
                        Some(Command::Steer(text)) | Some(Command::Prompt(text)) => {
                            if let Err(error) = control.steer(text).await {
                                report(&mut events, OctetEvent::Failed(format!(
                                    "could not steer: {error}"
                                )));
                            }
                        }
                        // Both change what the run is built on, and usage is
                        // read from a settled agent; the UI only offers them
                        // when idle, and says so if one slips through.
                        Some(Command::Compact { .. } | Command::Navigate { .. })
                        | Some(Command::Fork { .. }) => {
                            report(
                                &mut events,
                                OctetEvent::Failed(
                                    "Wait until octet is idle, then do that.".to_string(),
                                ),
                            );
                        }
                        // The level and the model are applied between turns:
                        // the agent is borrowed by the running turn, and a
                        // mid-request change would not reach the request under
                        // way.
                        Some(Command::Reason(value)) => {
                            pending_reasoning = Some(value);
                        }
                        Some(Command::Model(id)) => {
                            pending_model = Some(id);
                        }
                        Some(Command::Usage) => {
                            report(
                                &mut events,
                                OctetEvent::Failed(
                                    "Wait until octet is idle, then ask for usage.".to_string(),
                                ),
                            );
                        }
                    },
                }
            };
            drop(run);
            if let Some(id) = pending_model.take() {
                match select_model(&mut agent, &mut config, &id) {
                    Ok(()) => {
                        report(
                            &mut events,
                            OctetEvent::Reasoning(reasoning_value(&agent)),
                        );
                        report(&mut events, OctetEvent::Model { id });
                    }
                    Err(error) => report(
                        &mut events,
                        OctetEvent::Failed(format!("could not switch model: {error}")),
                    ),
                }
            }
            if let Some(value) = pending_reasoning.take() {
                match agent.set_reasoning(crate::octet::reasoning::config(&value)) {
                    Ok(()) => report(&mut events, OctetEvent::Reasoning(value)),
                    Err(error) => report(
                        &mut events,
                        OctetEvent::Failed(format!("could not set the thinking level: {error}")),
                    ),
                }
            }
            let aborted = aborted || matches!(reason, Some(Reason::Aborted | Reason::Failed));
            let failed = matches!(reason, Some(Reason::Failed));
            report(&mut events, OctetEvent::Settled { aborted });
            if aborted && failed {
                break;
            }
        }
    });
    (
        SessionHandle {
            commands: command_sender,
        },
        events,
    )
}

enum Reason {
    Completed,
    Aborted,
    Failed,
}

fn reason_kind(reason: &FinishReason) -> Reason {
    match reason {
        FinishReason::Completed | FinishReason::MaxTurns => Reason::Completed,
        FinishReason::Aborted => Reason::Aborted,
        FinishReason::Failed(_) => Reason::Failed,
    }
}

/// The reasoning selection this model starts on: `Off` when it accepts it,
/// otherwise the model's own default (or first advertised choice).
pub fn initial_reasoning(model: &octet_ai::Model) -> octet_ai::ReasoningConfig {
    let off = octet_ai::ReasoningConfig::Off;
    match &model.spec.capabilities.reasoning {
        None => off,
        Some(capability) if capability.supports(&off) => off,
        Some(capability) => capability
            .default_selection()
            .unwrap_or(octet_ai::ReasoningConfig::Off),
    }
}

/// Moves the agent to another catalog model, between runs. octet appends the
/// choice to the session itself, so the file remembers it.
fn select_model(agent: &mut Agent, config: &mut SessionConfig, id: &str) -> Result<(), String> {
    let model = crate::octet::models::resolve(id)?;
    let reasoning = initial_reasoning(&model);
    let label = reasoning.provider_value().unwrap_or("off").to_string();
    agent
        .select_model_at_idle(model.clone(), reasoning, label)
        .map_err(|error| error.to_string())?;
    config.model = model;
    Ok(())
}

/// The selector the agent is thinking at, as the picker names it.
fn reasoning_value(agent: &Agent) -> String {
    agent
        .reasoning()
        .provider_value()
        .unwrap_or("off")
        .to_string()
}

fn build_agent(config: &SessionConfig) -> Result<Agent, String> {
    if let Some(parent) = config.session_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let session = if config.session_file.exists() {
        Session::open(&config.session_file)
            .map_err(|error| format!("could not open {}: {error}", config.session_file.display()))?
    } else {
        Session::create(&config.session_file).map_err(|error| {
            format!(
                "could not create {}: {error}",
                config.session_file.display()
            )
        })?
    };
    let mut extensions = ExtensionHost::new();
    extensions.load(&CoreTools);
    let mut sandbox = SandboxConfig::new(&config.workspace);
    sandbox.allow_edit = true;
    sandbox.allow_write = true;
    sandbox.allow_shell = true;
    sandbox.allow_process = true;
    Agent::new(AgentConfig {
        client: octet_ai::AiClient::new(),
        model: config.model.clone(),
        session,
        system: config.system.clone(),
        sandbox,
        // The approval card that turns these into grants is the next step; until
        // then mutations and shell calls are refused instead of allowed.
        effect_broker: EffectBroker::new(EffectPolicy::Controlled),
        extensions,
        max_turns: None,
        // `Off` is the historical default, but it is not every model's: a
        // route that advertises only effort levels (`low`/`high`/`max`, as a
        // gateway often does) rejects `Off` outright, and octet turns that
        // into "Reasoning is unsupported" before the request is sent. Ask the
        // model what it accepts instead of assuming.
        reasoning: initial_reasoning(&config.model),
        reasoning_mode: octet_ai::ReasoningMode::Standard,
        cache_retention: octet_ai::CacheRetention::Short,
        session_id: None,
    })
    .map_err(|error| format!("could not start the agent: {error}"))
}

/// One octet event into the ones the transcript understands.
fn translate(event: AgentEvent) -> Vec<OctetEvent> {
    match event {
        AgentEvent::OutputDelta { channel, text } => {
            let channel = match channel {
                OutputChannel::Text => Channel::Text,
                OutputChannel::Reasoning => Channel::Reasoning,
            };
            vec![OctetEvent::Delta { channel, text }]
        }
        AgentEvent::TurnFinished { .. } => vec![OctetEvent::TurnFinished],
        AgentEvent::ToolStarted { id, name, args } => vec![OctetEvent::ToolStarted {
            id: id.0.clone(),
            name,
            args,
        }],
        AgentEvent::ToolFinished {
            id,
            result,
            duration,
        } => {
            let (text, is_error) = match result {
                Ok(output) => {
                    let is_error = output.is_error();
                    (output.text, is_error)
                }
                Err(error) => (format!("{error}"), true),
            };
            vec![OctetEvent::ToolFinished {
                id: id.0.clone(),
                text,
                is_error,
                duration_ms: duration.as_millis() as u64,
            }]
        }
        AgentEvent::ToolProgress {
            id,
            progress: ToolProgress::Confirmation(confirmation),
        } => vec![OctetEvent::Approval(ApprovalRequest {
            id: id.0,
            confirmation,
        })],
        AgentEvent::ToolPolicyDecision { name, decision, .. } if !decision.allowed => {
            vec![OctetEvent::Denied {
                name,
                code: decision
                    .denial_code
                    .map(|code| format!("{code:?}"))
                    .unwrap_or_default(),
            }]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod model_switch_tests {
    use super::*;

    fn config(model: &str, directory: &std::path::Path) -> SessionConfig {
        SessionConfig {
            workspace: directory.to_path_buf(),
            session_file: directory.join("session.jsonl"),
            system: String::new(),
            model: crate::octet::models::resolve(model).expect("a catalog model"),
        }
    }

    #[test]
    fn a_switch_moves_the_agent_and_keeps_the_session_file() {
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-model-switch-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a temp directory");
        let mut config = config("gpt-4o-mini", &directory);
        let file = config.session_file.clone();
        let mut agent = build_agent(&config).expect("an agent");

        select_model(&mut agent, &mut config, "claude-fable-5").expect("a switch");

        assert_eq!(agent.model().spec.id.0, "claude-fable-5");
        assert_eq!(config.model.spec.id.0, "claude-fable-5");
        assert!(!reasoning_value(&agent).is_empty());
        assert!(file.exists(), "the switch writes to the same session file");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn an_unknown_model_is_not_switched() {
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-model-unknown-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a temp directory");
        let mut config = config("gpt-4o-mini", &directory);
        let mut agent = build_agent(&config).expect("an agent");

        assert!(select_model(&mut agent, &mut config, "no-such-model").is_err());
        assert_eq!(agent.model().spec.id.0, "gpt-4o-mini");

        let _ = std::fs::remove_dir_all(&directory);
    }
}

#[cfg(test)]
mod reasoning_start_tests {
    use super::*;
    use octet_ai::types::{ReasoningCapability, ReasoningOptions};
    use octet_ai::{ReasoningConfig, ReasoningControl, ReasoningEffort};

    fn model_with(reasoning: Option<ReasoningCapability>) -> octet_ai::Model {
        let spec = octet_ai::ModelSpec {
            id: octet_ai::ModelId("t".into()),
            endpoint: octet_ai::EndpointId("e".into()),
            api_name: "t".into(),
            display_name: None,
            protocol: octet_ai::Protocol::OpenAiChat,
            capabilities: octet_ai::Capabilities {
                responses_features: Default::default(),
                input_modalities: octet_ai::ModalitySet::none(),
                output_modalities: octet_ai::ModalitySet::none(),
                tools: true,
                parallel_tool_calls: false,
                reasoning,
                responses_lite: false,
                agent_delegation: None,
                structured_output: false,
                deferred_tool_loading: false,
            },
            limits: octet_ai::ModelLimits {
                context_window: 1000,
                max_output_tokens: 100,
            },
            pricing: None,
            cache: Default::default(),
            preset: Default::default(),
            context_window_options: None,
        };
        octet_ai::Model {
            spec: std::sync::Arc::new(spec),
            endpoint: std::sync::Arc::new(octet_ai::Endpoint {
                id: octet_ai::EndpointId("e".into()),
                base_url: url::Url::parse("http://localhost/").unwrap(),
                auth: octet_ai::Auth::bearer("k"),
                default_headers: http::HeaderMap::new(),
                transport: octet_ai::EndpointTransport::Http,
                runtime: Default::default(),
                timeout: std::time::Duration::from_secs(1),
            }),
        }
    }

    fn effort_only(values: &[&str]) -> Option<ReasoningCapability> {
        Some(ReasoningCapability {
            options: Some(ReasoningOptions {
                values: values.iter().map(|v| v.to_string()).collect(),
                default: None,
            }),
            control: ReasoningControl::Effort,
            exposes_text: true,
            preserves_state: true,
            effort_budgets: None,
            openai_chat_mode: Default::default(),
            min_effort: ReasoningEffort::Low,
            max_effort: ReasoningEffort::Max,
        })
    }

    #[test]
    fn a_model_without_reasoning_starts_off() {
        let model = model_with(None);
        assert_eq!(initial_reasoning(&model), ReasoningConfig::Off);
    }

    #[test]
    fn a_model_that_accepts_off_starts_off() {
        let model = model_with(effort_only(&["none", "low", "high"]));
        assert_eq!(initial_reasoning(&model), ReasoningConfig::Off);
    }

    /// The bug behind "Reasoning is unsupported": a gateway that advertises
    /// only effort levels has no `Off` choice, so starting there made octet
    /// reject every request before it was sent.
    #[test]
    fn a_model_without_off_starts_on_its_own_default() {
        let model = model_with(effort_only(&["low", "high", "max"]));
        let start = initial_reasoning(&model);
        assert_ne!(start, ReasoningConfig::Off);
        assert_eq!(start, ReasoningConfig::Effort(ReasoningEffort::Low));
    }
}
