//! A stand-in llama-server for a press that ends a reply's thinking.
//!
//! `POST /v1/chat/completions` streams a reply that is still thinking, under
//! one completion id ([`REPLY_ID`]), and holds it open until a press arrives
//! (or [`HOLD`] passes); then it writes the answer and ends.
//! `POST /v1/chat/completions/control` records the press and answers what
//! the test set, llama-server's 200 `{"success": true}` unless told
//! otherwise. Every request is recorded, its path, its content type and its
//! body, so a test compares what reached the server with what llama-server
//! is documented to take.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Response, StatusCode, Uri, header};
use axum::routing::post;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::Notify;

/// The completion id every chunk of the stand-in's reply carries.
pub(crate) const REPLY_ID: &str = "chatcmpl-standin-7";

/// How long the reply waits for a press before it goes on to its answer.
pub(crate) const HOLD: Duration = Duration::from_secs(10);

/// One request the stand-in received.
#[derive(Debug, Clone)]
pub(crate) struct Seen {
    pub(crate) path: String,
    pub(crate) content_type: Option<String>,
    pub(crate) body: Value,
}

/// A stand-in llama-server, served until the test ends.
pub(crate) struct StandIn {
    pub(crate) port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
    answer: Arc<Mutex<(u16, String)>>,
    /// Fires when a reply is streaming and holding for its press.
    pub(crate) holding: Arc<Notify>,
}

impl StandIn {
    /// Every request, in the order they arrived.
    pub(crate) fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// The presses alone.
    pub(crate) fn presses(&self) -> Vec<Seen> {
        self.seen()
            .into_iter()
            .filter(|seen| seen.path == "/v1/chat/completions/control")
            .collect()
    }

    /// The chat requests alone.
    pub(crate) fn chats(&self) -> Vec<Seen> {
        self.seen()
            .into_iter()
            .filter(|seen| seen.path == "/v1/chat/completions")
            .collect()
    }

    /// Answer each press with `status` and `body`.
    pub(crate) fn answer(&self, status: u16, body: &str) {
        *self.answer.lock().unwrap() = (status, body.to_owned());
    }
}

/// llama-server's frame of `delta`, under [`REPLY_ID`].
fn chunk(delta: &str, finish: Option<&str>) -> String {
    let finish = finish.map_or_else(|| "null".to_owned(), |f| format!("\"{f}\""));
    format!(
        "data: {{\"choices\":[{{\"delta\":{delta},\"finish_reason\":{finish},\"index\":0}}],\
         \"created\":1,\"id\":\"{REPLY_ID}\",\"model\":\"m\",\"object\":\"chat.completion.chunk\"}}\n\n"
    )
}

/// Start a stand-in on a port the system picks.
pub(crate) async fn standin() -> StandIn {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let answer = Arc::new(Mutex::new((200, "{\"success\":true}".to_owned())));
    let pressed = Arc::new(Notify::new());
    let holding = Arc::new(Notify::new());
    let app = {
        let (seen, answer, pressed, holding) = (
            Arc::clone(&seen),
            Arc::clone(&answer),
            Arc::clone(&pressed),
            Arc::clone(&holding),
        );
        Router::new().fallback(post(move |uri: Uri, headers: HeaderMap, body: Bytes| {
            let (seen, answer, pressed, holding) = (
                Arc::clone(&seen),
                Arc::clone(&answer),
                Arc::clone(&pressed),
                Arc::clone(&holding),
            );
            async move {
                let path = uri.path().to_owned();
                seen.lock().unwrap().push(Seen {
                    path: path.clone(),
                    content_type: headers
                        .get(header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned),
                    body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                });
                if path == "/v1/chat/completions/control" {
                    let (status, text) = answer.lock().unwrap().clone();
                    pressed.notify_one();
                    return Response::builder()
                        .status(StatusCode::from_u16(status).unwrap())
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(text))
                        .unwrap();
                }
                reply(pressed, holding)
            }
        }))
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.ok() });
    StandIn {
        port,
        seen,
        answer,
        holding,
    }
}

/// A reply that thinks, holds for its press, then answers.
fn reply(pressed: Arc<Notify>, holding: Arc<Notify>) -> Response<Body> {
    let thinking = chunk(r#"{"reasoning_content":"Let me think."}"#, None);
    let stream = futures_util::stream::unfold(0_u8, move |step| {
        let (pressed, holding, thinking) =
            (Arc::clone(&pressed), Arc::clone(&holding), thinking.clone());
        async move {
            let part = match step {
                0 => thinking,
                1 => {
                    holding.notify_one();
                    let _ = tokio::time::timeout(HOLD, pressed.notified()).await;
                    chunk(r#"{"content":"The answer."}"#, None)
                }
                2 => chunk("{}", Some("stop")),
                3 => "data: [DONE]\n\n".to_owned(),
                _ => return None,
            };
            Some((Ok::<_, std::io::Error>(Bytes::from(part)), step + 1))
        }
    });
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .body(Body::from_stream(stream))
        .unwrap()
}
