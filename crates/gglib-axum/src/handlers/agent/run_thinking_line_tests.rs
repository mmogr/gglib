//! An agent run's thinking line: its `reasoning_delta`s give it, it reaches
//! a reader beside the log with no seq, it is gone from the frame that
//! starts a tool call, a tool loop's next step starts afresh, and the logged
//! frames are the loop's events as ever.

use std::time::Duration;

use futures_util::StreamExt as _;
use gglib_core::domain::agent::{AgentEvent, ToolCall, ToolCallWriting, ToolResult};
use gglib_core::ports::{RunEvent, RunEvents, RunsPort as _, thinking_data};
use serde_json::json;

use super::compose::frame;
use super::run_fixture::{End, LOCAL, logged, paced, settled, start, state};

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

/// What a reader that joins once the run has logged the first `events` of
/// [`tool_loop`] is handed next, within `wait`; the run is cancelled after.
async fn joining_after(events: usize, wait: Duration) -> Option<RunEvent> {
    let (_dir, state) = state().await;
    let script = tool_loop().into_iter().take(events).collect();
    let (p, _) = paced(script, End::Hang, Duration::ZERO);
    start(&state, "a1", None, p).await;
    logged(&state, "a1", events).await;
    let cursor = u32::try_from(events).unwrap();
    let mut joining = state.runs.events(&LOCAL, "a1", cursor).unwrap();

    let got = tokio::time::timeout(wait, joining.next())
        .await
        .ok()
        .flatten();

    state.runs.cancel(&LOCAL, "a1").unwrap();
    settled(&state).await;
    got
}

fn line(text: &str) -> RunEvent {
    RunEvent::Thinking {
        data: thinking_data(text).into(),
    }
}

#[tokio::test]
async fn a_reader_that_joins_while_the_model_thinks_gets_the_line() {
    assert_eq!(
        joining_after(2, Duration::from_secs(2)).await,
        Some(line(FIRST))
    );
}

/// The model has started writing a call: that stretch is over.
#[tokio::test]
async fn a_reader_that_joins_after_the_call_is_written_gets_no_line() {
    assert_eq!(joining_after(3, Duration::from_millis(200)).await, None);
}

/// The step after the tool's result starts afresh: its first line goes out
/// at once, though the last went out moments before, and the first step's
/// unfinished paragraph ("It") is not part of it.
#[tokio::test]
async fn the_step_after_a_tool_call_gives_its_own_line() {
    assert_eq!(
        joining_after(7, Duration::from_secs(2)).await,
        Some(line(SECOND))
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
