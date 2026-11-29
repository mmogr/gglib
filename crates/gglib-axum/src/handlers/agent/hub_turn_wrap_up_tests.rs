//! A run asked to wrap up its thinking, through this machine's real
//! endpoint to a stand-in llama-server whose reply is still thinking: the
//! server receives one press naming that reply's completion id, as
//! llama-server documents it, the run goes on to its answer, and its log
//! holds the mark. Asked again while the answer is written, nothing is sent.
//! For an agent run and for a plain chat run.

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use gglib_core::domain::runs::{RunInfo, RunStatus};
use gglib_core::ports::{RunEvent, RunScope, RunsPort as _};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::hub_turn_endpoint_tests::{frames, status};
use super::hub_turn_tests::turn;
use super::start;
use crate::handlers::agent::endpoint_fixture::{Daemon, NAME, daemon};
use crate::handlers::agent::run_fixture::saved;
use crate::handlers::agent::thinking_llama::{
    CALLED_TOOL, ThinkingLlama, reply_id, thinking_llama, thinking_llama_that_calls,
};
use crate::state::AppState;
use gglib_core::domain::agent::THINKING_WRAPPED_UP_KEY;

const KEY: &str = "sk-this-machines-endpoint";
const LOCAL: RunScope = RunScope::Local;
pub(super) const MARK: &str = "thinking_wrapped_up";

/// The frames run `id` has logged so far, read without waiting for its end.
pub(super) async fn so_far(state: &AppState, id: &str) -> Vec<Value> {
    let mut events = state.runs.events(&LOCAL, id, 0).unwrap();
    let mut logged = Vec::new();
    while let Ok(Some(RunEvent::Frame { data, .. })) = tokio::time::timeout(
        Duration::from_millis(50),
        futures_util::StreamExt::next(&mut events),
    )
    .await
    {
        logged.push(serde_json::from_str(&data).unwrap_or(Value::Null));
    }
    logged
}

/// Wait until run `id` has logged a frame `found` is true of.
pub(super) async fn until_logged(
    state: &AppState,
    id: &str,
    found: impl Fn(&Value) -> bool + Sync,
) {
    let waited = tokio::time::timeout(Duration::from_secs(10), async {
        while !so_far(state, id).await.iter().any(&found) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "{:?}", so_far(state, id).await);
}

/// Whether `frame` is an agent event of `kind`.
pub(super) fn agent(kind: &'static str) -> impl Fn(&Value) -> bool + Sync {
    move |frame| frame["type"] == kind
}

/// Whether `frame` is a chunk whose delta has `key`.
pub(super) fn chunk_with(key: &'static str) -> impl Fn(&Value) -> bool + Sync {
    move |frame| frame.pointer(&format!("/choices/0/delta/{key}")).is_some()
}

/// The presses `llama` received are exactly one per reply named, each the
/// request `control_request.md` describes: a POST of JSON whose body is the
/// reply's id and the action, and nothing else.
fn assert_pressed(llama: &ThinkingLlama, replies: &[usize]) {
    let presses = llama.presses();
    let want: Vec<Value> = replies
        .iter()
        .map(|&n| json!({ "id": reply_id(n), "action": "reasoning_end" }))
        .collect();
    let bodies: Vec<Value> = presses.iter().map(|p| p.body.clone()).collect();
    assert_eq!(bodies, want, "{presses:?}");
    for press in &presses {
        assert_eq!(press.content_type.as_deref(), Some("application/json"));
    }
}

/// Ask run `id` to wrap up at the daemon's own route,
/// `POST /api/runs/{id}/wrap-up`: the run as the route answers it.
async fn wrap_up_at_the_route(state: &AppState, id: &str) -> RunInfo {
    let request = Request::post(format!("/runs/{id}/wrap-up"))
        .body(Body::empty())
        .unwrap();
    let app = crate::routes::api_routes().with_state(state.clone());
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).expect("the run")
}

fn marks(logged: &[Value]) -> usize {
    logged.iter().filter(|f| f["type"] == MARK).count()
}

/// An agent run, asked at the daemon's route: the press reaches the
/// stand-in through the endpoint with the endpoint's key, the run answers,
/// and its log holds one mark. A second press while the answer is written
/// sends nothing. Its turn's request armed reasoning control, through the
/// endpoint unchanged.
#[tokio::test]
async fn an_agent_run_asked_to_wrap_up_presses_once_and_goes_on_to_its_answer() {
    let llama = thinking_llama().await;
    let d: Daemon = daemon(llama.port, Some(KEY)).await;
    let chat = d.chat().await;
    start(&d.state, LOCAL, "w1", turn(chat, "hi"), None)
        .await
        .unwrap();
    // Told beforehand: before any thinking has arrived.
    let before = d.state.runs.get(&LOCAL, "w1").unwrap();
    llama.holding().await;
    until_logged(&d.state, "w1", agent("reasoning_delta")).await;

    let asked = wrap_up_at_the_route(&d.state, "w1").await;
    assert_eq!(asked.status, RunStatus::InProgress);
    assert!(
        asked.can_wrap_up,
        "a run on this machine's model can be wrapped up"
    );
    until_logged(&d.state, "w1", agent("text_delta")).await;
    until_logged(&d.state, "w1", agent(MARK)).await;

    // The answer is being written: a press now sends nothing.
    let again = d.state.runs.wrap_up(&LOCAL, "w1").unwrap();
    assert_eq!(again.status, RunStatus::InProgress);
    llama.finish();
    let logged = frames(&d.state, &LOCAL, "w1").await;
    let ledger = d.dashboard(Some(KEY)).await;
    let ended = d.state.runs.get(&LOCAL, "w1").unwrap();
    let at = logged.iter().position(|f| f["type"] == MARK).unwrap();
    let mut from = d
        .state
        .runs
        .events(&LOCAL, "w1", u32::try_from(at).unwrap())
        .unwrap();
    let first = futures_util::StreamExt::next(&mut from).await;
    let saved = saved(&d.state, chat).await;
    d.stop().await;

    assert_pressed(&llama, &[1]);
    assert_eq!(marks(&logged), 1, "{logged:?}");
    assert_eq!(status(&d.state, &LOCAL, "w1"), RunStatus::Completed);
    // Whether a press can work is one answer for the run's life: before its
    // thinking, while it thinks, while it answers, and once it has ended.
    let told = [&before, &asked, &again, &ended].map(|info| info.can_wrap_up);
    assert_eq!(told, [true; 4]);
    // The mark is numbered: it moves `last_seq`, and a reader that comes back
    // from just before it is sent it first.
    assert_eq!(ended.last_seq as usize, logged.len());
    assert!(
        matches!(&first, Some(RunEvent::Frame { seq, data }) if *seq as usize == at + 1 && data.contains(MARK)),
        "{first:?}"
    );
    // One count, in the model's row, where a loop guard trip's is.
    assert_eq!(
        ledger["per_model_defects"][NAME]["thinking_wrapped_up"].as_u64(),
        Some(1),
        "{ledger}"
    );
    // Saved with the reply, on the row whose thinking was wrapped up.
    let marked: Vec<_> = saved
        .iter()
        .filter_map(|m| m.metadata.as_ref()?.get(THINKING_WRAPPED_UP_KEY))
        .collect();
    assert_eq!(marked, [&Value::Bool(true)], "{saved:?}");
    let chats = llama.chats();
    assert_eq!(chats[0].body["reasoning_control"], json!(true), "{chats:?}");
}

/// A plain chat run, whose log is the endpoint's chunks: the same one press,
/// the run's answer, and the mark among the chunks, which are chunks still.
#[tokio::test]
async fn a_plain_chat_run_asked_to_wrap_up_presses_once_and_goes_on_to_its_answer() {
    let llama = thinking_llama().await;
    let d = daemon(llama.port, Some(KEY)).await;
    let body = json!({ "model": NAME, "messages": [{ "role": "user", "content": "hi" }] });
    let created = d.state.runs.create(LOCAL, "c1", body).unwrap();
    assert!(created.info.can_wrap_up);
    llama.holding().await;
    until_logged(&d.state, "c1", chunk_with("reasoning_content")).await;

    d.state.runs.wrap_up(&LOCAL, "c1").unwrap();
    until_logged(&d.state, "c1", chunk_with("content")).await;
    until_logged(&d.state, "c1", agent(MARK)).await;
    d.state.runs.wrap_up(&LOCAL, "c1").unwrap();
    llama.finish();
    let logged = frames(&d.state, &LOCAL, "c1").await;
    d.stop().await;

    assert_pressed(&llama, &[1]);
    assert_eq!(marks(&logged), 1, "{logged:?}");
    for frame in logged.iter().filter(|f| f["type"] != MARK) {
        assert!(frame.get("choices").is_some(), "{frame}");
        assert_eq!(frame["id"], reply_id(1), "{frame}");
    }
    assert_eq!(status(&d.state, &LOCAL, "c1"), RunStatus::Completed);
    assert_eq!(llama.chats()[0].body["reasoning_control"], json!(true));
}

/// Wrap-up is not cancel: after a taken press the model goes on to call a
/// tool, the loop runs it, and the next step thinks again; a press then
/// names the new reply, and the log gets a second mark. The run ends
/// completed.
#[tokio::test]
async fn after_a_press_the_model_may_call_a_tool_and_the_next_stretch_is_pressed_anew() {
    let llama = thinking_llama_that_calls().await;
    let d = daemon(llama.port, None).await;
    let chat = d.chat().await;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_str().unwrap().to_owned();
    start(&d.state, LOCAL, "t1", turn(chat, "look"), Some(path))
        .await
        .unwrap();
    llama.holding().await;
    until_logged(&d.state, "t1", agent("reasoning_delta")).await;
    d.state.runs.wrap_up(&LOCAL, "t1").unwrap();
    until_logged(&d.state, "t1", agent("tool_call_complete")).await;

    llama.holding().await;
    let second = |f: &Value| f["type"] == "reasoning_delta";
    let waited = tokio::time::timeout(Duration::from_secs(10), async {
        while so_far(&d.state, "t1")
            .await
            .iter()
            .filter(|f| second(f))
            .count()
            < 2
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "{:?}", so_far(&d.state, "t1").await);
    d.state.runs.wrap_up(&LOCAL, "t1").unwrap();
    until_logged(&d.state, "t1", agent("text_delta")).await;
    llama.finish();
    let logged = frames(&d.state, &LOCAL, "t1").await;
    d.stop().await;

    assert_pressed(&llama, &[1, 2]);
    assert_eq!(marks(&logged), 2, "{logged:?}");
    let called = logged
        .iter()
        .any(|f| f["type"] == "tool_call_start" && f["tool_call"]["name"] == CALLED_TOOL);
    assert!(called, "{logged:?}");
    assert_eq!(status(&d.state, &LOCAL, "t1"), RunStatus::Completed);
}

/// A press llama-server does not take adds no mark and leaves the run going;
/// a second press after it may be sent again.
#[tokio::test]
async fn a_press_not_taken_adds_no_mark_and_may_be_sent_again() {
    let llama = thinking_llama().await;
    llama.answer(
        r#"{"success":false,"message":"reasoning control not enabled for this completion"}"#,
    );
    let d = daemon(llama.port, None).await;
    let chat = d.chat().await;
    start(&d.state, LOCAL, "n1", turn(chat, "hi"), None)
        .await
        .unwrap();
    llama.holding().await;
    until_logged(&d.state, "n1", agent("reasoning_delta")).await;

    d.state.runs.wrap_up(&LOCAL, "n1").unwrap();
    let sent = tokio::time::timeout(Duration::from_secs(10), async {
        while llama.presses().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(sent.is_ok());
    // The answer to the first is in once the run is open to a second.
    let resent = tokio::time::timeout(Duration::from_secs(10), async {
        while llama.presses().len() < 2 {
            d.state.runs.wrap_up(&LOCAL, "n1").unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(resent.is_ok(), "{:?}", llama.presses());
    assert_eq!(
        d.state.runs.get(&LOCAL, "n1").unwrap().status,
        RunStatus::InProgress
    );
    let logged = so_far(&d.state, "n1").await;
    llama.release();
    llama.finish();
    let ended = frames(&d.state, &LOCAL, "n1").await;
    let ledger = d.dashboard(None).await;
    d.stop().await;

    assert_eq!(marks(&logged), 0, "{logged:?}");
    assert_eq!(marks(&ended), 0, "{ended:?}");
    let counted = ledger["per_model_defects"][NAME]["thinking_wrapped_up"].as_u64();
    assert_eq!(counted.unwrap_or(0), 0, "{ledger}");
    assert_eq!(status(&d.state, &LOCAL, "n1"), RunStatus::Completed);
}
