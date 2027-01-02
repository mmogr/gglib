//! What a model, a tool or an engine wrote stays out of the log an agent run
//! writes, at every level, on a run that goes well and on each way a reply
//! goes wrong that has a case here.
//!
//! Each case runs the real [`AgentLoop`] over a scripted model, with marked
//! text where a conversation's would be, reads the log back, and looks for
//! the marks. It also looks for a line the case must write, so a capture
//! that caught nothing fails the case and does not pass it.
//!
//! What a log line may hold is in `CONTRIBUTING.md`, "What a log line may
//! hold": ids, statuses, counts and sizes.

mod common;

use std::sync::Arc;

use common::event_assertions::collect_events;
use common::mock_llm::{MockLlmPort, MockLlmResponse};
use common::mock_tools::{MockToolBehavior, MockToolExecutorPort};
use gglib_agent::AgentLoop;
use gglib_core::domain::agent::{AgentEvent, AgentMessage, LlmStreamEvent, ToolDefinition};
use gglib_core::log_capture::LogCapture;
use serde_json::json;
use tokio::sync::mpsc;

/// Every mark a case plants. None may reach the log, whichever case ran.
const MARKS: &[&str] = &[
    "PROMPT-SECRET",
    "REASON-SECRET",
    "ANSWER-SECRET",
    "NAME-SECRET",
    "ID-SECRET",
    "ARGUMENT-SECRET",
    "RESULT-SECRET",
    "ERROR-SECRET",
];

/// One run of the real loop over `llm`, with one tool, `search`, that answers
/// marked text: the log it wrote and the events it sent.
async fn run(llm: MockLlmPort, steps: usize) -> (String, Vec<AgentEvent>) {
    let log = LogCapture::start();
    let executor = MockToolExecutorPort::new().with_tool(
        ToolDefinition::new("search"),
        MockToolBehavior::Immediate {
            content: "RESULT-SECRET".into(),
        },
    );
    let agent = AgentLoop::build(Arc::new(llm) as _, Arc::new(executor), None);
    let (tx, rx) = mpsc::channel(128);
    let config = common::for_test(|c| c.max_iterations = steps);
    let _ = agent
        .run(vec![AgentMessage::user("PROMPT-SECRET")], config, tx)
        .await;
    let events = collect_events(rx).await;
    (log.text(), events)
}

/// The log says `line` and holds none of [`MARKS`]; the run's own events
/// hold `carried`, so the marked text did travel.
#[track_caller]
fn assert_logged_without_marks(log: &str, line: &str, events: &[AgentEvent], carried: &str) {
    assert!(log.contains(line), "`{line}` was not logged:\n{log}");
    for mark in MARKS {
        assert!(!log.contains(mark), "{mark} reached a log line:\n{log}");
    }
    let sent = format!("{events:?}");
    assert!(
        sent.contains(carried),
        "{carried} is not in the run's events: {sent}"
    );
}

fn tool_call(id: Option<&str>, name: Option<&str>, arguments: &str) -> LlmStreamEvent {
    LlmStreamEvent::ToolCallDelta {
        index: 0,
        id: id.map(str::to_owned),
        name: name.map(str::to_owned),
        arguments: Some(arguments.to_owned()),
    }
}

fn done(reason: &str) -> LlmStreamEvent {
    LlmStreamEvent::Done {
        finish_reason: Some(reason.to_owned()),
    }
}

/// A run that thinks, calls a tool and answers, with marked text in each.
#[tokio::test]
async fn a_run_that_goes_well_logs_none_of_what_it_carried() {
    let llm = MockLlmPort::new()
        .push_events(vec![
            LlmStreamEvent::ReasoningDelta {
                content: "REASON-SECRET".into(),
            },
            tool_call(
                Some("ID-SECRET"),
                Some("search"),
                r#"{"q":"ARGUMENT-SECRET"}"#,
            ),
            done("tool_calls"),
        ])
        .push(MockLlmResponse::text("ANSWER-SECRET"));

    let (log, events) = run(llm, 4).await;

    assert_logged_without_marks(&log, "LLM response received", &events, "ANSWER-SECRET");
    // The tool ran, and its result travelled too.
    assert!(
        format!("{events:?}").contains("RESULT-SECRET"),
        "{events:?}"
    );
}

/// The case this began with: a tool call whose arguments are not JSON.
#[tokio::test]
async fn tool_arguments_that_are_not_json_are_not_logged() {
    let llm = MockLlmPort::new().push_events(vec![
        tool_call(Some("ID-SECRET"), Some("NAME-SECRET"), "{ ARGUMENT-SECRET"),
        done("tool_calls"),
    ]);

    let (log, events) = run(llm, 4).await;

    assert_logged_without_marks(
        &log,
        "tool-call arguments are not valid JSON",
        &events,
        "NAME-SECRET",
    );
}

/// A call that ends with no id: the name it did carry is the model's word.
#[tokio::test]
async fn a_tool_call_with_no_id_is_logged_without_its_name() {
    let llm = MockLlmPort::new().push_events(vec![
        tool_call(None, Some("NAME-SECRET"), "{}"),
        done("tool_calls"),
    ]);

    let (log, events) = run(llm, 4).await;

    assert_logged_without_marks(
        &log,
        "aborting stream collection due to incomplete tool-call partial",
        &events,
        "NAME-SECRET",
    );
}

/// An id and a name sent twice for one call.
#[tokio::test]
async fn an_id_and_a_name_sent_twice_are_not_logged() {
    let llm = MockLlmPort::new()
        .push_events(vec![
            tool_call(Some("ID-SECRET"), Some("NAME-SECRET"), ""),
            tool_call(Some("ID-SECRET"), Some("NAME-SECRET"), "{}"),
            done("tool_calls"),
        ])
        .push(MockLlmResponse::text("ANSWER-SECRET"));

    let (log, events) = run(llm, 4).await;

    assert_logged_without_marks(
        &log,
        "ToolCallDelta overwrote existing id",
        &events,
        "NAME-SECRET",
    );
    assert!(
        log.contains("ToolCallDelta overwrote existing name"),
        "{log}"
    );
}

/// A run at its step limit whose closing reply is the engine's error.
#[tokio::test]
async fn an_engines_error_for_the_closing_reply_is_not_logged() {
    let llm = MockLlmPort::new()
        .push(MockLlmResponse::tool_call(
            "c1",
            "search",
            json!({ "q": "a" }),
        ))
        .push_events(vec![LlmStreamEvent::UpstreamError {
            message: "unparsed output: ERROR-SECRET".into(),
            error_type: "server_error".into(),
            code: "upstream_error".into(),
        }]);

    let (log, events) = run(llm, 1).await;

    assert_logged_without_marks(
        &log,
        "the closing reply at the step limit failed",
        &events,
        "RESULT-SECRET",
    );
}

/// A run at its step limit whose closing request is refused, with the
/// endpoint's own words in the error.
#[tokio::test]
async fn an_error_for_the_closing_request_is_not_logged() {
    let llm = MockLlmPort::new()
        .push(MockLlmResponse::tool_call(
            "c1",
            "search",
            json!({ "q": "a" }),
        ))
        .failing_with("400 Bad Request: the request was: ERROR-SECRET");

    let (log, events) = run(llm, 1).await;

    assert_logged_without_marks(
        &log,
        "the closing request at the step limit failed",
        &events,
        "RESULT-SECRET",
    );
}
