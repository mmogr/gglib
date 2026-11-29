//! The wire form of a run's events.

use std::time::Duration;

use axum::response::IntoResponse as _;
use futures_util::StreamExt as _;
use futures_util::stream;
use gglib_core::domain::runs::{RunInfo, RunKind, RunStatus};
use gglib_core::ports::{RunEvent, RunEvents};
use http_body_util::BodyExt as _;
use tokio_util::sync::CancellationToken;

use super::stream;

fn ended() -> RunInfo {
    RunInfo {
        id: "r1".into(),
        kind: RunKind::Chat,
        status: RunStatus::Completed,
        model: None,
        device: None,
        created_at_ms: 1,
        finished_at_ms: Some(2),
        conversation_id: None,
        last_seq: 2,
        error: None,
        frames: gglib_core::domain::runs::RunFrames::Openai,
        can_wrap_up: false,
    }
}

async fn body_of(events: RunEvents, shutdown: Option<CancellationToken>) -> String {
    let response = stream(events, shutdown).into_response();
    let bytes = tokio::time::timeout(Duration::from_secs(5), response.into_body().collect())
        .await
        .expect("the stream closes")
        .unwrap()
        .to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn each_event_carries_its_seq_and_the_end_carries_the_run() {
    let events: RunEvents = Box::pin(stream::iter([
        RunEvent::Frame {
            seq: 1,
            data: "{\"a\":1}".into(),
        },
        RunEvent::Frame {
            seq: 2,
            data: "{\"b\":2}".into(),
        },
        RunEvent::End(ended()),
    ]));

    let body = body_of(events, None).await;

    let info = serde_json::to_string(&ended()).unwrap();
    assert_eq!(
        body,
        format!(
            "id: 1\ndata: {{\"a\":1}}\n\nid: 2\ndata: {{\"b\":2}}\n\nevent: run\ndata: {info}\n\n"
        )
    );
}

#[tokio::test]
async fn the_stream_closes_when_the_daemon_stops() {
    let shutdown = CancellationToken::new();
    let events: RunEvents = Box::pin(
        stream::iter([RunEvent::Frame {
            seq: 1,
            data: "x".into(),
        }])
        .chain(stream::pending()),
    );
    let stopping = shutdown.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        stopping.cancel();
    });

    let body = body_of(events, Some(shutdown)).await;

    assert_eq!(body, "id: 1\ndata: x\n\n");
}

/// A tool call's start, the run's preview frame, the call's end, then the
/// run's end, as the SSE bytes a client reads. The preview is
/// `event: preview` with no `id:`, so a reconnect cursor never counts it.
fn preview_stream() -> Vec<RunEvent> {
    use gglib_core::domain::agent::{AgentEvent, ToolCall, ToolResult};
    let start = AgentEvent::ToolCallStart {
        tool_call: ToolCall {
            id: "call_1".into(),
            name: "builtin:generate_image".into(),
            arguments: serde_json::json!({ "prompt": "a red fox in snow" }),
        },
        display_name: "Generate Image".into(),
        args_summary: None,
        server: None,
    };
    let complete = AgentEvent::ToolCallComplete {
        tool_name: "builtin:generate_image".into(),
        result: ToolResult::text("call_1", "Drew 1 image.", true),
        wait_ms: 0,
        execute_duration_ms: 76_000,
        display_name: "Generate Image".into(),
        duration_display: "76.0s".into(),
    };
    let info = RunInfo {
        kind: RunKind::Agent,
        ..ended()
    };
    vec![
        RunEvent::Frame {
            seq: 1,
            data: serde_json::to_string(&start).unwrap().into(),
        },
        RunEvent::Preview {
            tool_call_id: "call_1".into(),
            data: r#"{"tool_call_id":"call_1","frame":{"mime":"image/png","step":3,"total":20,"b64":"iVBORw0KGgo="}}"#.into(),
        },
        RunEvent::Frame {
            seq: 2,
            data: serde_json::to_string(&complete).unwrap().into(),
        },
        RunEvent::End(info),
    ]
}

/// The checked-in `contracts/runs/preview_stream.txt` is exactly these
/// bytes. Run with `GGLIB_RECORD_CONTRACTS=1` to rewrite it after a
/// deliberate change.
#[tokio::test]
async fn a_preview_is_an_event_with_no_id_between_the_frames() {
    let body = body_of(Box::pin(stream::iter(preview_stream())), None).await;

    assert!(
        body.contains("\n\nevent: preview\ndata: {\"tool_call_id\":\"call_1\",\"frame\":"),
        "{body}"
    );
    let preview_block = body.split("\n\n").nth(1).unwrap();
    assert!(!preview_block.contains("id: "), "{preview_block}");

    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/runs/preview_stream.txt");
    if std::env::var_os("GGLIB_RECORD_CONTRACTS").is_some() {
        std::fs::write(&path, &body).expect("write preview_stream.txt");
    }
    let have = std::fs::read_to_string(&path).expect("read contracts/runs/preview_stream.txt");
    assert!(
        have == body,
        "contracts/runs/preview_stream.txt is stale; rerun with GGLIB_RECORD_CONTRACTS=1\n{body}"
    );
}

/// Two pieces of an agent run's thinking, the thinking line they give, the
/// answer text that ends that stretch, then the run's end, as the SSE bytes
/// a client reads. The line is `event: thinking` with no `id:`, its data
/// written by the serializer the run's log calls, from the line
/// `ThinkingLine` gives for those pieces.
fn thinking_stream() -> Vec<RunEvent> {
    use gglib_core::domain::agent::{AgentEvent, ThinkingLine};
    use gglib_core::ports::thinking_data;
    let pieces = [
        "Let me check the cache key first.",
        " It only uses the SKU.\n",
    ];
    let mut thinking = ThinkingLine::default();
    let now = std::time::Instant::now();
    let lines: Vec<String> = pieces
        .iter()
        .filter_map(|piece| thinking.push(piece, now))
        .collect();
    assert_eq!(lines, ["Let me check the cache key first."]);
    let frame = |event: &AgentEvent| serde_json::to_string(event).unwrap().into();
    let reasoning = |piece: &str| {
        frame(&AgentEvent::ReasoningDelta {
            content: piece.to_owned(),
        })
    };
    let answer = AgentEvent::TextDelta {
        content: "The cache key ignores the quantity.".into(),
    };
    assert!(answer.ends_thinking());
    let info = RunInfo {
        kind: RunKind::Agent,
        last_seq: 3,
        ..ended()
    };
    vec![
        RunEvent::Frame {
            seq: 1,
            data: reasoning(pieces[0]),
        },
        RunEvent::Frame {
            seq: 2,
            data: reasoning(pieces[1]),
        },
        RunEvent::Thinking {
            data: thinking_data(&lines[0]).into(),
        },
        RunEvent::Frame {
            seq: 3,
            data: frame(&answer),
        },
        RunEvent::End(info),
    ]
}

/// The checked-in `contracts/runs/thinking_stream.txt` is exactly these
/// bytes. Run with `GGLIB_RECORD_CONTRACTS=1` to rewrite it after a
/// deliberate change.
#[tokio::test]
async fn a_thinking_line_is_an_event_with_no_id_between_the_frames() {
    let body = body_of(Box::pin(stream::iter(thinking_stream())), None).await;

    let line_block = body.split("\n\n").nth(2).unwrap();
    assert_eq!(
        line_block,
        "event: thinking\ndata: {\"line\":\"Let me check the cache key first.\"}"
    );

    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/runs/thinking_stream.txt");
    if std::env::var_os("GGLIB_RECORD_CONTRACTS").is_some() {
        std::fs::write(&path, &body).expect("write thinking_stream.txt");
    }
    let have = std::fs::read_to_string(&path).expect("read contracts/runs/thinking_stream.txt");
    assert!(
        have == body,
        "contracts/runs/thinking_stream.txt is stale; rerun with GGLIB_RECORD_CONTRACTS=1\n{body}"
    );
}

/// The same stretch on a plain chat run, whose frames are the engine's own
/// chunks: two chunks of thinking, the thinking line they give, the chunk
/// whose `content` ends that stretch, then the run's end. No event says the
/// line is over: a client drops it on that chunk, which is the one
/// `LlmStreamEvent::ends_thinking` is true of.
fn chat_thinking_stream() -> Vec<RunEvent> {
    use gglib_core::domain::agent::{LlmStreamEvent, ThinkingLine};
    use gglib_core::ports::thinking_data;
    use gglib_core::sse::events_of;
    let chunk = |delta: serde_json::Value| {
        serde_json::json!({
            "choices": [{ "delta": delta, "finish_reason": null, "index": 0 }],
            "created": 1,
            "id": "chatcmpl-1",
            "model": "m",
            "object": "chat.completion.chunk",
        })
    };
    let thought = [
        chunk(serde_json::json!({ "reasoning_content": "Let me check the cache key first." })),
        chunk(serde_json::json!({ "reasoning_content": " It only uses the SKU.\n" })),
    ];
    let answer = chunk(serde_json::json!({ "content": "The cache key ignores the quantity." }));

    let mut thinking = ThinkingLine::default();
    let now = std::time::Instant::now();
    let mut lines = Vec::new();
    for payload in &thought {
        let events = events_of(payload);
        assert!(!events.iter().any(LlmStreamEvent::ends_thinking));
        for event in events {
            if let LlmStreamEvent::ReasoningDelta { content } = event {
                lines.extend(thinking.push(&content, now));
            }
        }
    }
    assert_eq!(lines, ["Let me check the cache key first."]);
    assert!(events_of(&answer).iter().any(LlmStreamEvent::ends_thinking));

    let info = RunInfo {
        last_seq: 3,
        ..ended()
    };
    vec![
        RunEvent::Frame {
            seq: 1,
            data: thought[0].to_string().into(),
        },
        RunEvent::Frame {
            seq: 2,
            data: thought[1].to_string().into(),
        },
        RunEvent::Thinking {
            data: thinking_data(&lines[0]).into(),
        },
        RunEvent::Frame {
            seq: 3,
            data: answer.to_string().into(),
        },
        RunEvent::End(info),
    ]
}

/// The checked-in `contracts/runs/thinking_stream_chat.txt` is exactly
/// these bytes. Run with `GGLIB_RECORD_CONTRACTS=1` to rewrite it after a
/// deliberate change.
#[tokio::test]
async fn a_plain_chat_runs_thinking_line_is_the_same_event_between_its_chunks() {
    let body = body_of(Box::pin(stream::iter(chat_thinking_stream())), None).await;

    let line_block = body.split("\n\n").nth(2).unwrap();
    assert_eq!(
        line_block,
        "event: thinking\ndata: {\"line\":\"Let me check the cache key first.\"}"
    );

    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/runs/thinking_stream_chat.txt");
    if std::env::var_os("GGLIB_RECORD_CONTRACTS").is_some() {
        std::fs::write(&path, &body).expect("write thinking_stream_chat.txt");
    }
    let have =
        std::fs::read_to_string(&path).expect("read contracts/runs/thinking_stream_chat.txt");
    assert!(
        have == body,
        "contracts/runs/thinking_stream_chat.txt is stale; rerun with GGLIB_RECORD_CONTRACTS=1\n{body}"
    );
}
