//! A draw the image runtime fails, in a turn sent with Draw from each door:
//! this machine's turn, a device's turn on a hub chat, and a chat run with
//! builtins. The run's event and the model's next request say the kind of
//! failure; the runtime's own words, which can name a file by its path, are
//! in the log and in neither. A saved tool row is written from that event
//! (`gglib_core::domain::agent::replay`), and a paired device that opens the
//! chat is given the row.

use std::io::Write;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use gglib_core::contracts::http::images::DrawingAvailability;
use gglib_core::domain::agent::AgentEvent;
use gglib_core::domain::chat::{ConversationSettings, NewConversation};
use gglib_core::domain::hub_chats::HubTurn;
use gglib_core::domain::{Machine, ModelRef};
use gglib_core::ports::{
    ImageBatch, ImageError, ImageGenerationPort, ImageProgress, ImageRequest, ModelRuntimeError,
    RunScope,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::handlers::agent::chat_turn::{self, Drawing};
use crate::handlers::agent::loop_request::LoopRequest;
use crate::handlers::agent::run_fixture::{device, state};
use crate::handlers::agent::turn_fixture::{DRAWS, model, turn};
use crate::state::AppState;

/// A file of the machine that draws, as the image runtime names one.
const PATH: &str = "/Users/someone/models/ae.safetensors";

/// An image driver that can draw, and fails every render with `failure`.
#[derive(Debug)]
struct Fails(ImageError);

#[async_trait]
impl ImageGenerationPort for Fails {
    async fn generate(
        &self,
        _request: ImageRequest,
        _progress: mpsc::Sender<ImageProgress>,
    ) -> Result<ImageBatch, ImageError> {
        Err(self.0.clone())
    }

    async fn drawing(&self, _chosen: Option<u32>) -> DrawingAvailability {
        DrawingAvailability::with("flux1-schnell")
    }
}

/// A daemon whose image driver fails every render with `failure`.
async fn failing(failure: ImageError) -> (tempfile::TempDir, AppState) {
    let (dir, state) = state().await;
    let mut state = Arc::into_inner(state).expect("the only handle");
    state.images = Arc::new(Fails(failure));
    (dir, Arc::new(state))
}

/// A turn on a new hub chat of `model_id`, sent with Draw in `scope`.
async fn hub_turn(state: &AppState, model_id: i64, scope: &RunScope) -> LoopRequest {
    let settings = ConversationSettings {
        model: Some(ModelRef {
            machine: Machine::Local,
            id: model_id,
        }),
        ..ConversationSettings::default()
    };
    let conversation_id = state
        .core
        .chat_history()
        .create_conversation(NewConversation {
            title: "t".to_owned(),
            model_id: None,
            system_prompt: None,
            settings: Some(settings),
        })
        .await
        .unwrap();
    let said = HubTurn {
        conversation_id,
        content: "a fox in the snow".to_owned(),
        images: Vec::new(),
        thinking: None,
        answer_saved: false,
        draw: true,
        image_model: None,
    };
    crate::handlers::agent::hub_turn::plan(state, scope, said, None)
        .await
        .unwrap()
        .chat
}

/// The chat request each door reads a message sent with Draw as.
async fn at_each_door(state: &AppState, served: i64) -> [(&'static str, LoopRequest); 3] {
    let page = hub_turn(state, served, &RunScope::Local).await;
    let hub = hub_turn(state, served, &device("phone")).await;
    let phone = json!({
        "model": "catalogue-name",
        "messages": [{ "role": "user", "content": "a fox in the snow" }],
    });
    let drawing = Drawing {
        draw: true,
        image_model: None,
    };
    let (_, kept) = chat_turn::read(state, &phone, drawing).await.unwrap();
    [
        ("this machine's turn", page),
        ("a device's turn", hub),
        ("a chat run with builtins", kept),
    ]
}

/// The bytes written to the log.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The text of the one tool message in `request`.
fn tool_message(request: &Value) -> String {
    let said: Vec<&Value> = request["messages"]
        .as_array()
        .expect("the request's messages")
        .iter()
        .filter(|message| message["role"] == "tool")
        .collect();
    assert_eq!(said.len(), 1, "one tool message: {request}");
    said[0]["content"].as_str().expect("its text").to_owned()
}

/// From every door, a draw the image runtime failed, or a model it could
/// not load, a missing file's included, is said by its kind in the run's
/// event and in what the chat model is sent next. The runtime's words and
/// the path in them are in neither, and are in the log.
#[tokio::test]
async fn a_failed_draw_is_said_by_its_kind_and_its_words_are_only_in_the_log() {
    let failures = [
        ImageError::Failed {
            message: format!("RUNTIME-WORDS cannot write '{PATH}'"),
        },
        ImageError::NotLoaded {
            message: format!("RUNTIME-WORDS cannot load component from '{PATH}'"),
        },
        ImageError::Runtime(ModelRuntimeError::ModelFileNotFound {
            model: "z-image".to_owned(),
            path: format!("{PATH}.RUNTIME-WORDS"),
        }),
    ];
    for failure in failures {
        let kind = failure.remote_sentence();
        assert!(failure.to_string().contains(PATH), "{failure}");
        assert!(
            !kind.contains(PATH) && !kind.contains("RUNTIME-WORDS"),
            "{kind}"
        );
        let (_dir, state) = failing(failure).await;
        let served = model(&state, |_| {}).await;

        for (door, chat) in at_each_door(&state, served).await {
            let captured = Captured::default();
            let writer = captured.clone();
            let subscriber = tracing_subscriber::fmt()
                .with_max_level(tracing::Level::TRACE)
                .with_ansi(false)
                .with_writer(move || writer.clone())
                .finish();
            // As in the runs' own privacy test: a second registered
            // dispatcher makes callsites other threads hit first consult
            // this one too.
            let capture = tracing::Dispatch::new(subscriber);
            let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
            let ran = {
                let _default = tracing::dispatcher::set_default(&capture);
                tracing::callsite::rebuild_interest_cache();
                turn(&state, served, chat, DRAWS).await
            };

            let results: Vec<_> = ran
                .events
                .iter()
                .filter_map(|event| match event {
                    AgentEvent::ToolCallComplete { result, .. } => Some(result),
                    _ => None,
                })
                .collect();
            assert_eq!(results.len(), 1, "{door}: {:?}", ran.events);
            assert!(!results[0].success, "{door}");
            assert_eq!(results[0].content, kind, "{door}");
            let events = format!("{:?}", ran.events);
            assert_eq!(ran.requests.len(), 2, "{door}: {events}");
            assert_eq!(tool_message(&ran.requests[1]), kind, "{door}");
            for sent in [events, ran.requests[1].to_string()] {
                for words in [PATH, "RUNTIME-WORDS"] {
                    assert!(!sent.contains(words), "{door}: {words} in {sent}");
                }
            }
            let log = captured.text();
            assert!(
                log.contains("RUNTIME-WORDS") && log.contains(PATH),
                "{door}: {log}"
            );
        }
    }
}

/// A refusal that is gglib's own sentence is said as it is, from every
/// door: nothing in it is the image runtime's.
#[tokio::test]
async fn gglibs_own_refusal_is_said_as_it_is() {
    let (_dir, state) = failing(ImageError::Stopped).await;
    let served = model(&state, |_| {}).await;

    for (door, chat) in at_each_door(&state, served).await {
        let ran = turn(&state, served, chat, DRAWS).await;

        assert_eq!(ran.requests.len(), 2, "{door}: {:?}", ran.events);
        assert_eq!(
            tool_message(&ran.requests[1]),
            "the image model was stopped before the picture was finished",
            "{door}"
        );
    }
}
