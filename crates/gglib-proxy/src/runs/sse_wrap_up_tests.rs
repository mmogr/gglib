//! A run whose thinking a person wrapped up, as the SSE bytes a client
//! reads: the mark is one logged frame, `{"type":"thinking_wrapped_up"}`,
//! numbered like any other, in an agent run's log and among a plain chat
//! run's chunks alike. Recorded as `contracts/runs/thinking_wrapped_up.txt`
//! and `contracts/runs/thinking_wrapped_up_chat.txt`, rewritten by
//! `GGLIB_RECORD_CONTRACTS=1`.

use std::time::Duration;

use axum::response::IntoResponse as _;
use futures_util::stream;
use gglib_core::domain::agent::{AgentEvent, LlmStreamEvent, ThinkingLine};
use gglib_core::domain::runs::{RunFrames, RunInfo, RunKind, RunStatus};
use gglib_core::ports::{RunEvent, RunEvents, thinking_data};
use gglib_core::sse::events_of;
use http_body_util::BodyExt as _;

use super::stream;

/// The mark, as both kinds of run log it.
const MARK: &str = r#"{"type":"thinking_wrapped_up"}"#;

fn ended(kind: RunKind) -> RunInfo {
    RunInfo {
        id: "r1".into(),
        kind,
        status: RunStatus::Completed,
        model: None,
        device: None,
        created_at_ms: 1,
        finished_at_ms: Some(2),
        conversation_id: None,
        last_seq: 4,
        error: None,
        frames: match kind {
            RunKind::Agent => RunFrames::Agent,
            RunKind::Chat => RunFrames::Openai,
        },
        can_wrap_up: false,
    }
}

async fn body_of(events: RunEvents) -> String {
    let response = stream(events, None).into_response();
    let bytes = tokio::time::timeout(Duration::from_secs(5), response.into_body().collect())
        .await
        .expect("the stream closes")
        .unwrap()
        .to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The two pieces of thinking a reply pressed while it thought logs.
const PIECES: [&str; 2] = [
    "Let me check the cache key first.",
    " It only uses the SKU.\n",
];

/// The thinking line [`PIECES`] give.
fn line() -> String {
    let mut thinking = ThinkingLine::default();
    let now = std::time::Instant::now();
    let lines: Vec<String> = PIECES
        .iter()
        .filter_map(|piece| thinking.push(piece, now))
        .collect();
    assert_eq!(lines, ["Let me check the cache key first."]);
    lines[0].clone()
}

/// The stretch, the line, the mark, then the answer: what a reply pressed
/// while it thought logs, `thought` being its two frames of thinking.
fn wrapped_up(kind: RunKind, thought: [String; 2], answer: String) -> Vec<RunEvent> {
    let [first, second] = thought;
    vec![
        RunEvent::Frame {
            seq: 1,
            data: first.into(),
        },
        RunEvent::Frame {
            seq: 2,
            data: second.into(),
        },
        RunEvent::Thinking {
            data: thinking_data(&line()).into(),
        },
        RunEvent::Frame {
            seq: 3,
            data: MARK.into(),
        },
        RunEvent::Frame {
            seq: 4,
            data: answer.into(),
        },
        RunEvent::End(ended(kind)),
    ]
}

/// Write or check the fixture at `contracts/runs/{name}`.
fn recorded(name: &str, body: &str) {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/runs")
        .join(name);
    if std::env::var_os("GGLIB_RECORD_CONTRACTS").is_some() {
        std::fs::write(&path, body).expect("write the fixture");
    }
    let have = std::fs::read_to_string(&path).expect("read the fixture");
    assert!(
        have == body,
        "contracts/runs/{name} is stale; rerun with GGLIB_RECORD_CONTRACTS=1\n{body}"
    );
}

/// The mark is the agent event `thinking_wrapped_up`, logged and numbered.
#[tokio::test]
async fn an_agent_runs_mark_is_a_numbered_frame_of_its_own() {
    let frame = |event: &AgentEvent| serde_json::to_string(event).unwrap();
    assert_eq!(frame(&AgentEvent::ThinkingWrappedUp), MARK);
    let thought = PIECES.map(|piece| {
        frame(&AgentEvent::ReasoningDelta {
            content: piece.to_owned(),
        })
    });
    let answer = AgentEvent::TextDelta {
        content: "The cache key ignores the quantity.".into(),
    };
    assert!(answer.ends_thinking());
    assert!(!AgentEvent::ThinkingWrappedUp.ends_thinking());
    let events = wrapped_up(RunKind::Agent, thought, frame(&answer));

    let body = body_of(Box::pin(stream::iter(events))).await;

    assert_eq!(
        body.split("\n\n").nth(3).unwrap(),
        format!("id: 3\ndata: {MARK}")
    );
    recorded("thinking_wrapped_up.txt", &body);
}

/// Among a plain chat run's chunks the mark is the same frame: no chunk of
/// the reply changes, and the mark has no `choices`, so a chunk reader finds
/// nothing of the reply in it.
#[tokio::test]
async fn a_plain_chat_runs_mark_is_the_same_frame_among_its_chunks() {
    let chunk = |delta: serde_json::Value| {
        serde_json::json!({
            "choices": [{ "delta": delta, "finish_reason": null, "index": 0 }],
            "created": 1,
            "id": "chatcmpl-1",
            "model": "m",
            "object": "chat.completion.chunk",
        })
        .to_string()
    };
    let thought = PIECES.map(|piece| chunk(serde_json::json!({ "reasoning_content": piece })));
    let answer = chunk(serde_json::json!({ "content": "The cache key ignores the quantity." }));
    let read = |text: &str| events_of(&serde_json::from_str(text).unwrap());
    assert!(read(&answer).iter().any(LlmStreamEvent::ends_thinking));
    assert!(read(MARK).is_empty());
    let events = wrapped_up(RunKind::Chat, thought, answer);

    let body = body_of(Box::pin(stream::iter(events))).await;

    assert_eq!(
        body.split("\n\n").nth(3).unwrap(),
        format!("id: 3\ndata: {MARK}")
    );
    recorded("thinking_wrapped_up_chat.txt", &body);
}
