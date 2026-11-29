//! What a press to wrap up thinking writes to the log, through this
//! machine's real endpoint to a stand-in llama-server: a press llama-server
//! took is one line naming the reply's id and the model, a press it did not
//! take is a line of its own, and neither the endpoint's control route nor
//! the run puts a prompt, a reply's thinking or answer, a request body or
//! the endpoint's key in any line, at any level.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gglib_core::ports::{RunScope, RunsPort as _};
use serde_json::json;

use super::hub_turn_endpoint_tests::frames;
use super::hub_turn_tests::turn;
use super::hub_turn_wrap_up_tests::{MARK, agent, chunk_with, until_logged};
use super::start;
use crate::handlers::agent::endpoint_fixture::{NAME, daemon};
use crate::handlers::agent::thinking_llama::{reply_id, thinking_llama};

const KEY: &str = "sk-KEY-SECRET";
const LOCAL: RunScope = RunScope::Local;

/// The endpoint's line for a press llama-server took.
pub(super) const TAKEN: &str = "a person wrapped up a reply's thinking";
/// The endpoint's line for a press it did not take.
const NOT_TAKEN: &str = "a press to end a reply's thinking was not taken";

/// What the log was written, as bytes.
#[derive(Clone, Default)]
pub(super) struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    pub(super) fn text(&self) -> String {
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

#[tokio::test]
async fn a_press_is_logged_by_its_id_and_model_and_nothing_a_run_carries() {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    // As in the runs' own privacy test: a second registered dispatcher makes
    // callsites other threads hit first consult this one too.
    let capture = tracing::Dispatch::new(subscriber);
    let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    let _default = tracing::dispatcher::set_default(&capture);
    tracing::callsite::rebuild_interest_cache();

    // Two presses llama-server takes: an agent run's, then a plain chat run's.
    let llama = thinking_llama().await;
    let d = daemon(llama.port, Some(KEY)).await;
    let chat = d.chat().await;
    start(&d.state, LOCAL, "w1", turn(chat, "PROMPT-SECRET"), None)
        .await
        .unwrap();
    llama.holding().await;
    until_logged(&d.state, "w1", agent("reasoning_delta")).await;
    d.state.runs.wrap_up(&LOCAL, "w1").unwrap();
    until_logged(&d.state, "w1", agent(MARK)).await;
    llama.finish();
    frames(&d.state, &LOCAL, "w1").await;

    let body =
        json!({ "model": NAME, "messages": [{ "role": "user", "content": "PROMPT-SECRET" }] });
    d.state.runs.create(LOCAL, "c1", body).unwrap();
    llama.holding().await;
    until_logged(&d.state, "c1", chunk_with("reasoning_content")).await;
    d.state.runs.wrap_up(&LOCAL, "c1").unwrap();
    until_logged(&d.state, "c1", agent(MARK)).await;
    llama.finish();
    frames(&d.state, &LOCAL, "c1").await;
    d.stop().await;

    // One it does not take.
    let refusing = thinking_llama().await;
    refusing.answer(
        r#"{"success":false,"message":"reasoning control not enabled for this completion"}"#,
    );
    let d = daemon(refusing.port, None).await;
    let chat = d.chat().await;
    start(&d.state, LOCAL, "n1", turn(chat, "PROMPT-SECRET"), None)
        .await
        .unwrap();
    refusing.holding().await;
    until_logged(&d.state, "n1", agent("reasoning_delta")).await;
    d.state.runs.wrap_up(&LOCAL, "n1").unwrap();
    let answered = tokio::time::timeout(Duration::from_secs(10), async {
        while !captured.text().contains(NOT_TAKEN) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(answered.is_ok(), "{}", captured.text());
    refusing.release();
    refusing.finish();
    frames(&d.state, &LOCAL, "n1").await;
    d.stop().await;

    let log = captured.text();
    let taken: Vec<&str> = log.lines().filter(|line| line.contains(TAKEN)).collect();
    assert_eq!(taken.len(), 2, "one line for each press taken:\n{log}");
    for (line, n) in taken.iter().zip([1, 2]) {
        assert!(line.contains(&format!("id={}", reply_id(n))), "{line}");
        assert!(line.contains(&format!("model={NAME}")), "{line}");
    }
    let not_taken = log.lines().filter(|line| line.contains(NOT_TAKEN)).count();
    assert_eq!(not_taken, 1, "{log}");
    for secret in [
        "PROMPT-SECRET",
        "KEY-SECRET",
        // The stand-in's thinking, and its answer.
        "Let me think",
        "The answer",
        // A press's body, and a turn's.
        "reasoning_end",
        "reasoning_control",
    ] {
        assert!(!log.contains(secret), "{secret} reached a log line:\n{log}");
    }
}
