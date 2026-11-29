//! A plain chat run's thinking line, against a fake proxy: its reasoning
//! gives the line beside the log, a role or progress frame leaves it, the
//! first answer text ends it, and every payload is logged as it came, byte
//! for byte.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use gglib_core::ports::{RunEvent, RunEvents, RunScope, RunsPort, thinking_data};
use serde_json::{Value, json};

use super::RunRegistry;
use super::chat::ChatExecutor;
use super::fake_proxy::{FakeProxy, STREAM_HEAD, door};
use super::test_executor::{HandClock, drain, next};

const LOCAL: RunScope = RunScope::Local;

const FIRST: &str = "Let me read the failing test first.";

fn request() -> Value {
    json!({ "model": "qwen", "messages": [{ "role": "user", "content": "find the bug" }] })
}

fn registry_on(proxy: &FakeProxy) -> RunRegistry {
    RunRegistry::new(
        Arc::new(ChatExecutor::new(door(proxy.addr, None))),
        HandClock::at(1_000).clock(),
    )
}

/// A payload whose delta is `delta`, as llama-server writes one.
fn chunk(delta: &Value) -> String {
    json!({ "choices": [{ "delta": delta, "finish_reason": null, "index": 0 }],
            "object": "chat.completion.chunk" })
    .to_string()
}

fn reasoning(text: &str) -> String {
    chunk(&json!({ "reasoning_content": text }))
}

fn answer(text: &str) -> String {
    chunk(&json!({ "content": text }))
}

/// llama-server's opening role frame, which says no text: `content` null.
fn role() -> String {
    chunk(&json!({ "role": "assistant", "content": null }))
}

fn say(proxy: &FakeProxy, payload: &str) {
    proxy.say(format!("data: {payload}\n\n"));
}

fn line(text: &str) -> RunEvent {
    RunEvent::Thinking {
        data: thinking_data(text).into(),
    }
}

/// Nothing more within a fifth of a second.
async fn nothing_more(events: &mut RunEvents) {
    let got = tokio::time::timeout(Duration::from_millis(200), events.next()).await;
    assert!(got.is_err(), "expected nothing, got {got:?}");
}

/// The data of the next event, which must be a logged frame numbered `seq`.
async fn frame(events: &mut RunEvents, seq: u32) -> String {
    match next(events).await {
        Some(RunEvent::Frame { seq: got, data }) if got == seq => data.to_string(),
        other => panic!("expected frame {seq}, got {other:?}"),
    }
}

#[tokio::test]
async fn a_plain_chat_run_says_its_thinking_in_one_line_until_the_answer_starts() {
    let mut proxy = FakeProxy::start().await;
    let runs = registry_on(&proxy);
    runs.create(LOCAL, "r1", request()).unwrap();
    (&mut proxy.seen).await.unwrap();
    proxy.say(STREAM_HEAD);
    let mut live = runs.events(&LOCAL, "r1", 0).unwrap();
    let progress = json!({ "choices": [{ "delta": { "role": "assistant", "content": null },
        "finish_reason": null, "index": 0 }],
        "prompt_progress": { "cache": 0, "processed": 62, "time_ms": 0, "total": 62 } })
    .to_string();
    let said = [
        progress,
        role(),
        reasoning("Let me read the failing"),
        reasoning(" test first.\n"),
        chunk(&json!({})),
        answer("The key"),
        json!({ "choices": [{ "delta": {}, "finish_reason": "stop", "index": 0 }] }).to_string(),
        json!({ "choices": [], "usage": { "completion_tokens": 4, "prompt_tokens": 62,
            "total_tokens": 66 } })
        .to_string(),
    ];

    for (seq, payload) in (1..).zip(&said[..3]) {
        say(&proxy, payload);
        assert_eq!(frame(&mut live, seq).await, *payload);
    }
    nothing_more(&mut live).await;
    say(&proxy, &said[3]);
    assert_eq!(frame(&mut live, 4).await, said[3]);
    assert_eq!(next(&mut live).await, Some(line(FIRST)));

    say(&proxy, &said[4]);
    assert_eq!(frame(&mut live, 5).await, said[4]);
    let mut joining = runs.events(&LOCAL, "r1", 5).unwrap();
    assert_eq!(
        next(&mut joining).await,
        Some(line(FIRST)),
        "an empty delta ends nothing"
    );

    say(&proxy, &said[5]);
    assert_eq!(frame(&mut live, 6).await, said[5]);
    nothing_more(&mut live).await;
    let mut late = runs.events(&LOCAL, "r1", 6).unwrap();
    nothing_more(&mut late).await;

    for payload in &said[6..] {
        say(&proxy, payload);
    }
    proxy.say("data: [DONE]\n\n");
    proxy.close();
    let (frames, info) = drain(runs.events(&LOCAL, "r1", 0).unwrap()).await;
    let logged: Vec<String> = frames.into_iter().map(|(_, data)| data).collect();
    assert_eq!(logged, said, "every payload is logged as it came");
    assert_eq!(info.expect("the run ends").last_seq, 8);
}

/// Each payload is logged as its bytes came, not as `serde_json` would
/// write it back: these have a space after each colon, their keys out of
/// order and escapes `serde_json` does not write, and the line still comes
/// from the reasoning they carry.
#[tokio::test]
async fn a_payload_is_logged_byte_for_byte_in_whatever_layout_it_came() {
    let mut proxy = FakeProxy::start().await;
    let runs = registry_on(&proxy);
    runs.create(LOCAL, "r1", request()).unwrap();
    (&mut proxy.seen).await.unwrap();
    proxy.say(STREAM_HEAD);
    let mut live = runs.events(&LOCAL, "r1", 0).unwrap();
    let said = [
        r#"{"object": "chat.completion.chunk", "choices": [{"index": 0, "finish_reason": null, "delta": {"reasoning_content": "Let me read the caf\u00e9 test first.\n"}}]}"#,
        r#"{"object": "chat.completion.chunk", "choices": [{"index": 0, "finish_reason": null, "delta": {"content": "The key \/ the quantity"}}]}"#,
        r#"{"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}"#,
    ];
    for payload in said {
        let written = serde_json::from_str::<Value>(payload).unwrap().to_string();
        assert_ne!(
            written, payload,
            "a payload serde_json writes back the same proves nothing"
        );
    }

    say(&proxy, said[0]);
    assert_eq!(frame(&mut live, 1).await, said[0]);
    assert_eq!(
        next(&mut live).await,
        Some(line("Let me read the caf\u{e9} test first."))
    );
    for payload in &said[1..] {
        say(&proxy, payload);
    }
    proxy.say("data: [DONE]\n\n");
    proxy.close();

    let (frames, info) = drain(runs.events(&LOCAL, "r1", 0).unwrap()).await;
    let logged: Vec<String> = frames.into_iter().map(|(_, data)| data).collect();
    assert_eq!(logged, said, "every payload is logged byte for byte");
    assert_eq!(info.expect("the run ends").last_seq, 3);
}

/// A payload that carries thinking and the first answer text at once ends
/// the stretch: no line is kept after it.
#[tokio::test]
async fn thinking_and_answer_in_one_payload_leave_no_line() {
    let mut proxy = FakeProxy::start().await;
    let runs = registry_on(&proxy);
    runs.create(LOCAL, "r1", request()).unwrap();
    (&mut proxy.seen).await.unwrap();
    proxy.say(STREAM_HEAD);
    let mut live = runs.events(&LOCAL, "r1", 0).unwrap();
    let both = chunk(
        &json!({ "reasoning_content": "Let me read the failing test first.\n",
        "content": "Hi" }),
    );

    say(&proxy, &both);

    assert_eq!(frame(&mut live, 1).await, both);
    nothing_more(&mut live).await;
    proxy.say("data: [DONE]\n\n");
    proxy.close();
}

/// A piece of a tool call ends the stretch as answer text does.
#[tokio::test]
async fn a_tool_call_ends_the_stretch() {
    let mut proxy = FakeProxy::start().await;
    let runs = registry_on(&proxy);
    runs.create(LOCAL, "r1", request()).unwrap();
    (&mut proxy.seen).await.unwrap();
    proxy.say(STREAM_HEAD);
    let mut live = runs.events(&LOCAL, "r1", 0).unwrap();
    let call = chunk(&json!({ "tool_calls": [{ "index": 0, "id": "c1",
        "function": { "name": "read_file", "arguments": "" } }] }));

    let thought = reasoning("Let me read the failing test first.\n");
    say(&proxy, &thought);
    assert_eq!(frame(&mut live, 1).await, thought);
    assert_eq!(next(&mut live).await, Some(line(FIRST)));
    say(&proxy, &call);

    assert_eq!(frame(&mut live, 2).await, call);
    nothing_more(&mut live).await;
    proxy.say("data: [DONE]\n\n");
    proxy.close();
}

/// A press taken mid-thinking adds the run's mark to the log, a frame of
/// gglib's own among the chunks, and alters none of them: every chunk the
/// proxy sent is logged byte for byte, in order, around it.
#[tokio::test]
async fn the_mark_is_logged_among_the_chunks_and_every_chunk_is_as_it_came() {
    let (mut proxy, presses) = FakeProxy::taking_presses().await;
    let runs = registry_on(&proxy);
    runs.create(LOCAL, "r1", request()).unwrap();
    (&mut proxy.seen).await.unwrap();
    proxy.say(STREAM_HEAD);
    let with_id = |delta: Value| {
        json!({ "choices": [{ "delta": delta, "finish_reason": null, "index": 0 }],
                "id": "chatcmpl-7", "object": "chat.completion.chunk" })
        .to_string()
    };
    let said = [
        with_id(json!({ "reasoning_content": "Let me read the caf\u{e9} test first.\n" })),
        with_id(json!({ "content": "It is the cache key." })),
    ];
    let mut live = runs.events(&LOCAL, "r1", 0).unwrap();
    say(&proxy, &said[0]);
    assert_eq!(frame(&mut live, 1).await, said[0]);

    runs.wrap_up(&LOCAL, "r1").unwrap();

    let mark = r#"{"type":"thinking_wrapped_up"}"#;
    loop {
        match next(&mut live).await {
            Some(RunEvent::Frame { seq: 2, data }) => {
                assert_eq!(&*data, mark);
                break;
            }
            Some(RunEvent::Thinking { .. }) => {}
            other => panic!("expected the mark, got {other:?}"),
        }
    }
    say(&proxy, &said[1]);
    proxy.say("data: [DONE]\n\n");
    proxy.close();

    let (frames, info) = drain(runs.events(&LOCAL, "r1", 0).unwrap()).await;
    let logged: Vec<String> = frames.into_iter().map(|(_, data)| data).collect();
    assert_eq!(logged, [said[0].as_str(), mark, said[1].as_str()]);
    assert_eq!(info.expect("the run ends").last_seq, 3);
    let sent = presses.lock().unwrap().clone();
    assert_eq!(
        sent,
        [json!({ "id": "chatcmpl-7", "action": "reasoning_end", "model": "qwen" })]
    );
}
