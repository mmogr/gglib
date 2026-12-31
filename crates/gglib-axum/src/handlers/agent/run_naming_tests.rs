//! A run names its chat as it ends: after its reply is saved, before its
//! readers are given the end, and only when it completed.

use std::time::Duration;

use gglib_app_services::Namer;
use gglib_core::domain::agent::INCOMPLETE_KEY;
use gglib_core::domain::chat::NewConversation;
use gglib_core::domain::runs::RunStatus;
use gglib_core::ports::RunsPort as _;
use gglib_runtime::Door;
use serde_json::Value;
use tokio::io::AsyncWriteExt as _;
use tokio::net::TcpListener;

use super::run_fixture::{
    End, LOCAL, finished_reply, logged, meta, prepared, reply, saved, settled, start, state,
};
use crate::state::AppState;

/// An endpoint to ask for a title, and a namer that asks it.
async fn endpoint() -> (TcpListener, Namer) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let door = Door {
        root_url: format!("http://{}", listener.local_addr().unwrap()),
        key: None,
        name: None,
    };
    (listener, Namer::new(door, "qwen".to_owned()))
}

/// A chat with no title.
async fn untitled(state: &AppState) -> i64 {
    let chat = NewConversation::default();
    let made = state.core.chat_history().create_conversation(chat).await;
    made.unwrap()
}

async fn title(state: &AppState, id: i64) -> String {
    let chat = state.core.chat_history().get_conversation(id).await;
    chat.unwrap().unwrap().title
}

/// A run of `chat` that completes, as far as the title it asks for: the
/// request, and the socket to answer on.
async fn asked_for_a_title(
    state: &AppState,
    run: &str,
    chat: i64,
) -> (gglib_test_http::Request, tokio::net::TcpStream) {
    let (listener, namer) = endpoint().await;
    let (mut p, _) = prepared(finished_reply(), End::Finish);
    p.namer = namer;
    start(state, run, Some(chat), p).await;
    let asked = tokio::time::timeout(Duration::from_secs(5), gglib_test_http::accept(&listener));
    asked.await.expect("a title is asked for").unwrap()
}

#[tokio::test]
async fn a_completed_run_ends_once_its_chat_is_named() {
    let (_dir, state) = state().await;
    let id = untitled(&state).await;
    let (request, mut socket) = asked_for_a_title(&state, "a1", id).await;

    let while_named = state.runs.get(&LOCAL, "a1").unwrap();
    let body = r#"{"title":"Prompt secrets"}"#;
    let answer = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(answer.as_bytes()).await.unwrap();
    settled(&state).await;

    let sent: Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(sent["questions"], serde_json::json!(["PROMPT-SECRET"]));
    assert_eq!(while_named.status, RunStatus::InProgress);
    let ended = state.runs.get(&LOCAL, "a1").unwrap();
    assert_eq!(ended.status, RunStatus::Completed);
    assert_eq!(title(&state, id).await, "Prompt secrets");
}

#[tokio::test]
async fn a_cancel_while_a_chat_is_named_calls_the_naming_off_and_nothing_else() {
    let (_dir, state) = state().await;
    let id = untitled(&state).await;
    // Held open and never answered: only the cancel ends the wait.
    let (_request, _socket) = asked_for_a_title(&state, "a1", id).await;

    let while_named = state.runs.cancel(&LOCAL, "a1").unwrap();
    // Within its five seconds, so on the cancel and not on the endpoint's ten.
    settled(&state).await;

    assert_eq!(while_named.status, RunStatus::InProgress);
    let ended = state.runs.get(&LOCAL, "a1").unwrap();
    assert_eq!(ended.status, RunStatus::Completed);
    assert_eq!(title(&state, id).await, "");
    let rows = saved(&state, id).await;
    assert_eq!(meta(rows.last().unwrap(), INCOMPLETE_KEY), Value::Null);
}

#[tokio::test]
async fn a_run_that_failed_or_was_cancelled_names_nothing() {
    let (_dir, state) = state().await;
    let (listener, namer) = endpoint().await;
    for (run, end) in [("a1", End::Fail), ("a2", End::Hang)] {
        let id = untitled(&state).await;
        let (mut p, _) = prepared(reply(), end);
        p.namer = namer.clone();
        start(&state, run, Some(id), p).await;
        logged(&state, run, reply().len()).await;
        state.runs.cancel(&LOCAL, run).unwrap();
        settled(&state).await;

        assert_eq!(title(&state, id).await, "");
    }
    let asked = tokio::time::timeout(
        Duration::from_millis(50),
        gglib_test_http::accept(&listener),
    );
    assert!(asked.await.is_err(), "no title is asked for");
}
