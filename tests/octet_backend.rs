//! Spike for the octet backend (see docs/OCTET_BACKEND.md): drives octet's
//! agent loop in-process, the way the app would once `src/pi.rs` is replaced.
//!
//! The model is a hand-written OpenAI-compatible SSE server on localhost, so
//! the test walks the same HTTP and stream-assembly path a real provider does.

#![allow(missing_docs)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use octet_agent::{
    Agent, AgentConfig, AgentEvent, CoreTools, EffectBroker, EffectPolicy, ExtensionHost,
    OutputChannel, SandboxConfig, Session,
};
use octet_ai::{
    AiClient, Auth, Capabilities, Endpoint, EndpointId, ModalitySet, Model, ModelId, ModelLimits,
    ModelSpec, Protocol, ReasoningConfig,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const ANSWER: &str = "Hello from octet.";

/// A local OpenAI chat-completions endpoint that streams [`ANSWER`] in chunks.
async fn scripted_endpoint() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut chunk = [0u8; 1024];
                // Read the request head; the body does not matter here.
                while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => request.extend_from_slice(&chunk[..read]),
                    }
                }
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                    )
                    .await;
                for piece in ANSWER.as_bytes().chunks(5) {
                    let text = String::from_utf8_lossy(piece);
                    let event = serde_json::json!({
                        "id": "chatcmpl-1",
                        "object": "chat.completion.chunk",
                        "created": 0,
                        "model": "scripted",
                        "choices": [{"index": 0, "delta": {"content": text}, "finish_reason": null}],
                    });
                    let _ = socket
                        .write_all(format!("data: {event}\n\n").as_bytes())
                        .await;
                }
                let final_chunk = serde_json::json!({
                    "id": "chatcmpl-1",
                    "object": "chat.completion.chunk",
                    "created": 0,
                    "model": "scripted",
                    "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 5, "completion_tokens": 4, "total_tokens": 9},
                });
                let _ = socket
                    .write_all(format!("data: {final_chunk}\n\ndata: [DONE]\n\n").as_bytes())
                    .await;
                let _ = socket.shutdown().await;
            });
        }
    });
    format!("http://127.0.0.1:{port}/v1/")
}

/// A plain OpenAI-compatible model pointing at `base_url`.
fn scripted_model(base_url: &str) -> Model {
    Model {
        spec: Arc::new(ModelSpec {
            id: ModelId("scripted".to_string()),
            endpoint: EndpointId("scripted".to_string()),
            api_name: "scripted".to_string(),
            display_name: Some("Scripted".to_string()),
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
                context_window: 128_000,
                max_output_tokens: 4096,
            },
            pricing: None,
            cache: Default::default(),
            preset: Default::default(),
            context_window_options: None,
        }),
        endpoint: Arc::new(Endpoint {
            id: EndpointId("scripted".to_string()),
            base_url: url::Url::parse(base_url).unwrap(),
            auth: Auth::bearer("test-key"),
            default_headers: http::HeaderMap::new(),
            transport: octet_ai::EndpointTransport::Http,
            runtime: Default::default(),
            timeout: Duration::from_secs(20),
        }),
    }
}

fn workspace() -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "pi-gpui-octet-spike-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn octet_runs_a_turn_in_process() {
    let directory = workspace();
    let base_url = scripted_endpoint().await;

    let mut extensions = ExtensionHost::new();
    extensions.load(&CoreTools);
    let mut sandbox = SandboxConfig::new(&directory);
    sandbox.allow_edit = false;

    let mut agent = Agent::new(AgentConfig {
        client: AiClient::new(),
        model: scripted_model(&base_url),
        session: Session::create(directory.join("session.jsonl")).unwrap(),
        system: "You are a scripted test agent.".to_string(),
        sandbox,
        effect_broker: EffectBroker::new(EffectPolicy::UnsafeHost),
        extensions,
        max_turns: Some(2),
        reasoning: ReasoningConfig::Off,
        reasoning_mode: octet_ai::ReasoningMode::Standard,
        cache_retention: octet_ai::CacheRetention::Short,
        session_id: None,
    })
    .unwrap();

    let mut run = agent.prompt("Say hello.").await.unwrap();
    let mut answer = String::new();
    let mut finished = false;
    while let Some(event) = futures::StreamExt::next(&mut run).await {
        match event {
            AgentEvent::OutputDelta { channel, text } => {
                if channel == OutputChannel::Text {
                    answer.push_str(&text);
                }
            }
            AgentEvent::RunFinished { .. } => {
                finished = true;
                break;
            }
            _ => {}
        }
    }

    assert!(finished, "the run should finish");
    assert_eq!(answer, ANSWER);

    // The turn is durable: octet wrote the session file itself.
    let session = std::fs::read_to_string(directory.join("session.jsonl")).unwrap();
    assert!(session.contains("\"type\":\"entry\""));
    assert!(session.contains("entry"));
    std::fs::remove_dir_all(&directory).ok();
}
