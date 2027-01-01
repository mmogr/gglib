//! When a chat is named, and what with: against an endpoint that gives one
//! answer and counts how often it is asked, over a database of its own.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gglib_core::domain::chat::{NewConversation, NewMessage};
use tokio::io::AsyncWriteExt as _;
use tokio::net::TcpListener;

use super::*;
use crate::test_support::test_core;

/// An endpoint that answers every title request with `title`: a namer that
/// asks it, and how often it was asked.
async fn endpoint(title: Option<&str>) -> (Namer, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let title = title.map(str::to_owned);
    let answer = serde_json::to_string(&TitleAnswer { title }).expect("JSON");
    tokio::spawn(async move {
        while let Ok((request, mut socket)) = gglib_test_http::accept(&listener).await {
            assert!(request.head.starts_with("POST /v1/gglib/titles "));
            count.fetch_add(1, Ordering::SeqCst);
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
                 connection: close\r\n\r\n{answer}",
                answer.len()
            );
            let _ = socket.write_all(reply.as_bytes()).await;
        }
    });
    let door = crate::proxy_door::local_door(addr, None);
    (Namer::new(door, "7".to_owned()), asked)
}

/// A chat called `title` that holds `questions`, each with its reply.
async fn chat(history: &ChatHistoryService, title: &str, questions: &[&str]) -> i64 {
    let chat = NewConversation {
        title: title.to_owned(),
        ..NewConversation::default()
    };
    let id = history.create_conversation(chat).await.expect("a chat");
    for question in questions {
        for (role, content) in [
            (MessageRole::User, *question),
            (MessageRole::Assistant, "A reply."),
        ] {
            let message = NewMessage {
                conversation_id: id,
                role,
                content: content.to_owned(),
                metadata: None,
                images: Vec::new(),
            };
            history.save_message(message).await.expect("saved");
        }
    }
    id
}

/// What a chat called `title` that holds `questions` is called once
/// [`name_chat`] has run with an endpoint that answers `answer`, and how
/// often the endpoint was asked.
async fn named(title: &str, questions: &[&str], answer: Option<&str>) -> (String, usize) {
    let core = test_core().await;
    let history = core.chat_history();
    let id = chat(history, title, questions).await;
    let (namer, asked) = endpoint(answer).await;

    name_chat(history, &namer, id).await;

    let chat = history.get_conversation(id).await.expect("read");
    (chat.expect("the chat").title, asked.load(Ordering::SeqCst))
}

#[tokio::test]
async fn an_untitled_chat_is_named_and_one_with_a_title_is_left_alone() {
    let question = "why is my sqlite query slow?";
    let given = Some("Slow SQLite query");

    let untitled = named("", &[question], given).await;
    assert_eq!(untitled, ("Slow SQLite query".to_owned(), 1));

    let titled = named("Databases", &[question], given).await;
    assert_eq!(titled, ("Databases".to_owned(), 0));

    // A chat whose earlier replies were stopped holds more questions by its
    // first that ends well.
    let late = named("", &[question, "and now?", "and now?"], given).await;
    assert_eq!(late, ("Slow SQLite query".to_owned(), 1));
}

#[tokio::test]
async fn a_chat_given_no_title_is_called_by_its_first_question_from_its_second_on() {
    let first = named("", &["hi"], None).await;
    assert_eq!(first, (String::new(), 1));

    for questions in [&["hi", "ok"][..], &["hi", "ok", "and now?"]] {
        let later = named("", questions, None).await;
        assert_eq!(later, ("hi".to_owned(), 1), "{questions:?}");
    }
}

#[tokio::test]
async fn an_endpoint_that_gives_no_answer_settles_nothing() {
    let core = test_core().await;
    let history = core.chat_history();
    let id = chat(history, "", &["hi", "ok"]).await;
    // Bound and let go: nothing listens there.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let gone = listener.local_addr().expect("addr");
    drop(listener);
    let namer = Namer::new(crate::proxy_door::local_door(gone, None), "7".to_owned());

    name_chat(history, &namer, id).await;

    let chat = history.get_conversation(id).await.expect("read");
    assert_eq!(chat.expect("the chat").title, "");
}
