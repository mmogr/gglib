//! A scripted agent loop for the agent run's tests, and a daemon context of
//! its own for any handler's.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use gglib_core::domain::agent::{AgentConfig, AgentEvent, AgentMessage, ToolCall, ToolResult};
use gglib_core::domain::chat::{Message, NewConversation};
use gglib_core::domain::runs::{RunInfo, RunKind};
use gglib_core::domain::{Machine, ModelRef};
use gglib_core::ports::{
    AgentError, AgentLoopPort, AgentRunOutput, Created, RunScope, RunsPort as _,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::compose::Prepared;
use super::launch::{Transcript, launch_turn, ready};
use crate::error::HttpError;
use crate::state::AppState;

pub(super) const LOCAL: RunScope = RunScope::Local;

/// Paired device `name`'s scope.
pub(in crate::handlers) fn device(name: &str) -> RunScope {
    RunScope::Device(name.to_owned())
}

pub(super) enum End {
    Finish,
    Fail,
    Hang,
    Panic,
}

/// A loop that sends its events, then ends as told. Counts its own drops.
pub(super) struct Scripted {
    events: Vec<AgentEvent>,
    end: End,
    dropped: Arc<AtomicUsize>,
    /// How long it waits after each event.
    pace: Duration,
}

pub(super) struct Dropped(Arc<AtomicUsize>);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl AgentLoopPort for Scripted {
    async fn run(
        &self,
        _messages: Vec<AgentMessage>,
        _config: AgentConfig,
        tx: mpsc::Sender<AgentEvent>,
    ) -> Result<AgentRunOutput, AgentError> {
        let _guard = Dropped(Arc::clone(&self.dropped));
        for event in &self.events {
            let _ = tx.send(event.clone()).await;
            tokio::time::sleep(self.pace).await;
        }
        match self.end {
            End::Finish => Ok(AgentRunOutput {
                answer: String::new(),
                history: Vec::new(),
                total_iterations: 1,
                total_completion_tokens: None,
            }),
            End::Fail => Err(AgentError::LoopDetected {
                signature: "SIGNATURE-SECRET".to_owned(),
            }),
            End::Hang => std::future::pending().await,
            End::Panic => panic!("the scripted loop panicked"),
        }
    }
}

pub(in crate::handlers) async fn state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let state = crate::bootstrap::bootstrap(crate::ServerConfig {
        base_port: Some(19_200),
        llama_server_path: "/nonexistent/llama-server".into(),
        sd_server_path: "/nonexistent/sd-server".into(),
        max_concurrent_agent_loops: 1,
        db_path: Some(dir.path().join("gglib.db")),
        device_keys_path: Some(dir.path().join("remote_devices")),
    })
    .await
    .expect("bootstrap an isolated context");
    // A turn whose model loads dials this machine's endpoint, turning it on
    // where the settings say when it is off. Its stored port is one this
    // process holds for good, so such a turn is refused at the door and no
    // test ever binds the default port, which the user's own gglib may hold.
    let held = std::net::TcpListener::bind("127.0.0.1:0").expect("a port to hold");
    let port = held.local_addr().unwrap().port();
    Box::leak(Box::new(held));
    let update = gglib_core::SettingsUpdate {
        proxy_port: Some(Some(port)),
        ..gglib_core::SettingsUpdate::default()
    };
    state.core.settings().update(update).await.unwrap();
    (dir, Arc::new(state))
}

/// An image driver that can draw: `drawing` names `flux1-schnell`, with
/// whatever was chosen as its id,
/// and `generate` is never reached by a test that only composes.
#[derive(Debug)]
pub(in crate::handlers) struct CanDraw;

#[async_trait::async_trait]
impl gglib_core::ports::ImageGenerationPort for CanDraw {
    async fn generate(
        &self,
        _request: gglib_core::ports::ImageRequest,
        _progress: mpsc::Sender<gglib_core::ports::ImageProgress>,
    ) -> Result<gglib_core::ports::ImageBatch, gglib_core::ports::ImageError> {
        Err(gglib_core::ports::ImageError::Failed {
            message: "a test's driver draws nothing".to_owned(),
        })
    }

    async fn drawing(
        &self,
        chosen: Option<u32>,
    ) -> gglib_core::contracts::http::images::DrawingAvailability {
        gglib_core::contracts::http::images::DrawingAvailability {
            model_id: chosen,
            ..gglib_core::contracts::http::images::DrawingAvailability::with("flux1-schnell")
        }
    }
}

/// [`state`], on a machine whose image driver can draw.
pub(in crate::handlers) async fn drawing_state() -> (tempfile::TempDir, AppState) {
    let (dir, state) = state().await;
    let mut state = Arc::into_inner(state).expect("the only handle");
    state.images = Arc::new(CanDraw);
    (dir, Arc::new(state))
}

pub(super) fn user() -> AgentMessage {
    AgentMessage::User {
        content: "PROMPT-SECRET".to_owned(),
        images: Vec::new(),
    }
}

pub(super) fn prepared(events: Vec<AgentEvent>, end: End) -> (Prepared, Arc<AtomicUsize>) {
    paced(events, end, Duration::ZERO)
}

/// As [`prepared`], waiting `pace` after each event.
pub(super) fn paced(
    events: Vec<AgentEvent>,
    end: End,
    pace: Duration,
) -> (Prepared, Arc<AtomicUsize>) {
    let dropped = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel(64);
    let agent_loop = Arc::new(Scripted {
        events,
        end,
        dropped: Arc::clone(&dropped),
        pace,
    });
    let door = gglib_runtime::Door {
        root_url: "http://127.0.0.1:9".to_owned(),
        key: None,
        name: None,
    };
    let prepared = Prepared {
        agent_loop,
        messages: vec![user()],
        config: AgentConfig::default(),
        tx,
        rx,
        // A run on no model of this machine's; a test of what a local run
        // is made by resolves one (see `run_made_tests`).
        made_by: gglib_app_services::transcript::MadeBy {
            model: "qwen".to_owned(),
            quantization: None,
            device: None,
            context_size: None,
        },
        local_model: None,
        far_model: None,
        // A scripted loop has no reply a press could reach, and no endpoint
        // that could name its chat.
        presser: gglib_app_services::Presser::new(door.clone(), "qwen".to_owned()),
        namer: gglib_app_services::Namer::new(door, "qwen".to_owned()),
        wrap_ups: None,
    };
    (prepared, dropped)
}

/// A turn with reasoning and a tool call, then the answer.
pub(super) fn reply() -> Vec<AgentEvent> {
    vec![
        AgentEvent::ReasoningDelta {
            content: "REASON-SECRET".to_owned(),
        },
        AgentEvent::TextDelta {
            content: "Looking.".to_owned(),
        },
        AgentEvent::ToolCallStart {
            tool_call: ToolCall {
                id: "c1".to_owned(),
                name: "read_file".to_owned(),
                arguments: json!({ "path": "ARGUMENT-SECRET" }),
            },
            display_name: "Read File".to_owned(),
            args_summary: None,
            server: None,
        },
        AgentEvent::ToolCallComplete {
            tool_name: "read_file".to_owned(),
            result: ToolResult::text("c1".to_owned(), "RESULT-SECRET".to_owned(), true),
            wait_ms: 0,
            execute_duration_ms: 1,
            display_name: "Read File".to_owned(),
            duration_display: "1ms".to_owned(),
        },
        AgentEvent::IterationComplete {
            iteration: 1,
            tool_calls: 1,
        },
        AgentEvent::TextDelta {
            content: "ANSWER-SECRET".to_owned(),
        },
    ]
}

pub(super) fn finished_reply() -> Vec<AgentEvent> {
    let mut events = reply();
    events.push(AgentEvent::FinalAnswer {
        content: "ANSWER-SECRET".to_owned(),
    });
    events
}

pub(super) async fn conversation(state: &AppState) -> i64 {
    state
        .core
        .chat_history()
        .create_conversation(NewConversation {
            title: "t".to_owned(),
            ..NewConversation::default()
        })
        .await
        .unwrap()
}

/// A transcript saved to `conversation`, its message after the rest.
pub(super) fn saving(conversation: i64) -> Transcript {
    Transcript {
        conversation_id: Some(conversation),
        answer_saved: false,
        remember: None,
        remember_folder: None,
    }
}

/// Start run `id` in `scope` on the scripted loop `p`, as a turn starts one
/// once its loop is ready (`launch::launch_turn`): the run reserved on the
/// model `p` was made by and answered at once, then its rows written and
/// its loop run as the run's own work.
pub(super) fn launch(
    state: &AppState,
    id: &str,
    scope: RunScope,
    transcript: Transcript,
    p: Prepared,
    slot: impl Into<super::slot_line::Slot>,
) -> Result<Created, HttpError> {
    let run = (RunKind::Agent, p.made_by.model.clone().into());
    launch_turn(state, id, scope, run, transcript, ready(p), slot)
}

pub(super) async fn start(
    state: &AppState,
    id: &str,
    conversation: Option<i64>,
    p: Prepared,
) -> RunInfo {
    let created = launch(
        state,
        id,
        LOCAL,
        Transcript {
            conversation_id: conversation,
            answer_saved: false,
            remember: None,
            remember_folder: None,
        },
        p,
        super::compose::take_permit(state).expect("a free slot"),
    )
    .expect("started");
    assert!(created.created);
    created.info
}

/// Every run has ended and handled its end.
pub(super) async fn settled(state: &AppState) {
    tokio::time::timeout(Duration::from_secs(5), state.runs.drained())
        .await
        .expect("every run ends within five seconds");
}

pub(super) async fn saved(state: &AppState, conversation: i64) -> Vec<Message> {
    state
        .core
        .chat_history()
        .get_messages(conversation)
        .await
        .unwrap()
}

pub(super) fn meta(row: &Message, key: &str) -> Value {
    row.metadata
        .as_ref()
        .and_then(|m| m.get(key))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Wait until the run has logged `events` events: its loop is running.
pub(super) async fn logged(state: &AppState, id: &str, events: usize) {
    let events = u32::try_from(events).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while state.runs.get(&LOCAL, id).unwrap().last_seq < events {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the events are logged within five seconds");
}

/// How many frames a run's stream gives, and the end it closes with.
pub(super) async fn drain(mut events: gglib_core::ports::RunEvents) -> (usize, Option<RunInfo>) {
    use futures_util::StreamExt as _;
    let mut frames = 0;
    let read = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = events.next().await {
            match event {
                gglib_core::ports::RunEvent::Frame { .. } => frames += 1,
                gglib_core::ports::RunEvent::Preview { .. }
                | gglib_core::ports::RunEvent::Thinking { .. } => {}
                gglib_core::ports::RunEvent::End(info) => return Some(info),
            }
        }
        None
    })
    .await
    .expect("the stream ends within five seconds");
    (frames, read)
}

/// This machine's `qwen`, by its id: the one catalogued, else one added. A
/// chat names its model by id; a name alone is never looked up.
pub(super) async fn qwen(state: &AppState) -> ModelRef {
    let found = state.core.models().get("qwen").await.unwrap();
    let id = if let Some(model) = found {
        model.id
    } else {
        super::turn_fixture::model(state, |m| {
            "qwen".clone_into(&mut m.name);
            m.file_path = "/models/qwen.gguf".into();
        })
        .await
    };
    ModelRef {
        machine: Machine::Local,
        id,
    }
}
