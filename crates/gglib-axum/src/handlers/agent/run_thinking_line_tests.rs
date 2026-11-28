//! An agent run's thinking line: its `reasoning_delta`s give it, it reaches
//! a reader beside the log with no seq, it is gone from the frame that
//! starts answer text or a tool call, a tool loop's next step starts afresh,
//! and the logged frames are the loop's events as ever.

use std::time::Duration;

use futures_util::StreamExt as _;
use gglib_core::domain::agent::{AgentEvent, ToolCall, ToolCallWriting, ToolResult};
use gglib_core::ports::{RunEvent, RunEvents, RunsPort as _, thinking_data};
use serde_json::json;

use super::compose::frame;
use super::run_fixture::{End, LOCAL, paced, settled, start, state};

const FIRST: &str = "Let me look at cache.py first.";
const SECOND: &str = "The key ignores the quantity.";

fn reasoning(content: &str) -> AgentEvent {
    AgentEvent::ReasoningDelta {
        content: content.to_owned(),
    }
}

fn text(content: &str) -> AgentEvent {
    AgentEvent::TextDelta {
        content: content.to_owned(),
    }
}

/// A turn that thinks, reads a file, thinks again, and answers.
fn tool_loop() -> Vec<AgentEvent> {
    vec![
        reasoning("Let me look at cache.py"),
        reasoning(" first.\n\nIt"),
        AgentEvent::ToolCallWriting(ToolCallWriting {
            tool_name: "read_file".to_owned(),
            display_name: "Read File".to_owned(),
            tokens: 1,
        }),
        AgentEvent::ToolCallStart {
            tool_call: ToolCall {
                id: "c1".to_owned(),
                name: "read_file".to_owned(),
                arguments: json!({ "path": "shop/cache.py" }),
            },
            display_name: "Read File".to_owned(),
            args_summary: None,
            server: None,
        },
        AgentEvent::ToolCallComplete {
            tool_name: "read_file".to_owned(),
            result: ToolResult::text("c1", "def line_key(sku, qty): return sku", true),
            wait_ms: 0,
            execute_duration_ms: 1,
            display_name: "Read File".to_owned(),
            duration_display: "1ms".to_owned(),
        },
        AgentEvent::IterationComplete {
            iteration: 1,
            tool_calls: 1,
        },
        reasoning(" The key ignores the quantity.\n"),
        text("The cache key leaves out the quantity."),
        AgentEvent::FinalAnswer {
            content: "The cache key leaves out the quantity.".to_owned(),
        },
    ]
}

async fn read_all(mut events: RunEvents) -> Vec<RunEvent> {
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut items = Vec::new();
        while let Some(item) = events.next().await {
            items.push(item);
        }
        items
    })
    .await
    .expect("the run ends within five seconds")
}

/// What a reader was given, in order: each frame's `type` and each line.
fn shown(items: &[RunEvent]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            RunEvent::Frame { data, .. } => {
                let frame: serde_json::Value = serde_json::from_str(data).unwrap();
                Some(frame["type"].as_str().unwrap().to_owned())
            }
            RunEvent::Thinking { data } => Some(format!("thinking {data}")),
            RunEvent::Preview { .. } | RunEvent::End(_) => None,
        })
        .collect()
}

#[tokio::test]
async fn a_live_reader_gets_each_steps_line_until_the_frame_that_ends_it() {
    let (_dir, state) = state().await;
    let (p, _) = paced(tool_loop(), End::Finish, Duration::from_millis(50));
    start(&state, "a1", None, p).await;

    let items = read_all(state.runs.events(&LOCAL, "a1", 0).unwrap()).await;
    settled(&state).await;

    let first = format!("thinking {}", thinking_data(FIRST));
    let second = format!("thinking {}", thinking_data(SECOND));
    assert_eq!(
        shown(&items),
        [
            "reasoning_delta",
            "reasoning_delta",
            first.as_str(),
            "tool_call_writing",
            "tool_call_start",
            "tool_call_complete",
            "iteration_complete",
            "reasoning_delta",
            second.as_str(),
            "text_delta",
            "final_answer",
        ]
    );
}

/// The log is the loop's events, each as `frame` writes it, and nothing
/// else; a reader of the ended run is handed no line.
#[tokio::test]
async fn the_logged_frames_are_the_loops_events_and_no_line() {
    let (_dir, state) = state().await;
    let (p, _) = paced(tool_loop(), End::Finish, Duration::ZERO);
    start(&state, "a1", None, p).await;
    read_all(state.runs.events(&LOCAL, "a1", 0).unwrap()).await;
    settled(&state).await;

    let log = read_all(state.runs.events(&LOCAL, "a1", 0).unwrap()).await;

    let frames: Vec<String> = log
        .iter()
        .filter_map(|item| match item {
            RunEvent::Frame { data, .. } => Some(data.to_string()),
            _ => None,
        })
        .collect();
    let expected: Vec<String> = tool_loop().iter().map(frame).collect();
    assert_eq!(frames, expected);
    assert!(
        log.iter().all(|i| !matches!(i, RunEvent::Thinking { .. })),
        "an ended run hands out no line"
    );
    let info = state.runs.get(&LOCAL, "a1").unwrap();
    assert_eq!(info.last_seq as usize, expected.len());
}
