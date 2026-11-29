//! A stand-in llama-server whose reply is still thinking, behind the real
//! endpoint, for a run asked to wrap up its thinking.
//!
//! Each `POST /v1/chat/completions` streams one reply under its own
//! completion id (`chatcmpl-standin-1`, `-2`, … in the order they came): a
//! piece of thinking, then it holds until a press for that id arrives (or
//! [`HOLD`] passes); then the first piece of its answer, then it holds again
//! until the test lets it finish ([`ThinkingLlama::finish`]). One started
//! by [`thinking_llama_that_calls`] answers its first turn with a call of
//! [`CALLED_TOOL`] after its thinking, as a model that goes on to a tool
//! after its thinking is ended does. `POST /v1/chat/completions/control`
//! records the press and answers llama-server's `{"success": true}`, or
//! what the test set ([`ThinkingLlama::answer`]), which ends no hold.
//! Standing in for a paired machine's proxy too, it answers a model's
//! lookup there (`GET /v1/gglib/models/{id}/detail`) with [`FAR_DETAIL`].
//! Every request is recorded with its path, content type, bearer and body.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, Response, Uri, header};
use axum::routing::any;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::Notify;

/// How long a reply holds for a press, or for the test to let it finish.
pub(super) const HOLD: Duration = Duration::from_secs(10);

/// The tool a first turn that offers tools calls once its thinking ends.
pub(super) const CALLED_TOOL: &str = "builtin:list_directory";

/// A paired machine's answer to the lookup of its model 3, as a gglib
/// proxy writes it.
pub(super) const FAR_DETAIL: &str = r#"{"detail":{"id":3,"name":"org/qwen3","paramCountB":8.0,
    "quantization":"Q4_K_M","addedAt":"2026-10-01 09:00:00","isServing":true,"metadata":{}}}"#;

/// The completion id of the `n`th reply, from 1.
pub(super) fn reply_id(n: usize) -> String {
    format!("chatcmpl-standin-{n}")
}

/// One request the stand-in received.
#[derive(Debug, Clone)]
pub(super) struct Seen {
    pub(super) path: String,
    pub(super) content_type: Option<String>,
    /// Its `Authorization` header, whole.
    pub(super) bearer: Option<String>,
    pub(super) body: Value,
}

#[derive(Default)]
struct Shared {
    seen: Mutex<Vec<Seen>>,
    /// What a press is answered with; `{"success": true}` when unset.
    answer: Mutex<Option<String>>,
    replies: AtomicUsize,
    pressed: Notify,
    finish: Notify,
    holding: Notify,
    /// Whether the first reply calls [`CALLED_TOOL`] after its thinking.
    calls_first: bool,
}

/// The stand-in, served until the test ends.
pub(super) struct ThinkingLlama {
    pub(super) port: u16,
    shared: Arc<Shared>,
}

impl ThinkingLlama {
    /// Every press it was sent, in order.
    pub(super) fn presses(&self) -> Vec<Seen> {
        self.seen("/v1/chat/completions/control")
    }

    /// Every chat request it was sent, in order.
    pub(super) fn chats(&self) -> Vec<Seen> {
        self.seen("/v1/chat/completions")
    }

    fn seen(&self, path: &str) -> Vec<Seen> {
        let seen = self.shared.seen.lock().unwrap();
        seen.iter().filter(|s| s.path == path).cloned().collect()
    }

    /// Answer each press with `body` from now on.
    pub(super) fn answer(&self, body: &str) {
        *self.shared.answer.lock().unwrap() = Some(body.to_owned());
    }

    /// Let a reply that holds for its press go on without one.
    pub(super) fn release(&self) {
        self.shared.pressed.notify_one();
    }

    /// Let the reply that holds after its first piece of answer finish.
    pub(super) fn finish(&self) {
        self.shared.finish.notify_one();
    }

    /// Wait until a reply is streaming and holding for its press.
    pub(super) async fn holding(&self) {
        tokio::time::timeout(HOLD, self.shared.holding.notified())
            .await
            .expect("a reply holds for its press");
    }
}

/// Start the stand-in on a port the system picks.
pub(super) async fn thinking_llama() -> ThinkingLlama {
    serve(Shared::default()).await
}

/// [`thinking_llama`], whose first reply calls [`CALLED_TOOL`] once its
/// thinking ends.
pub(super) async fn thinking_llama_that_calls() -> ThinkingLlama {
    serve(Shared {
        calls_first: true,
        ..Shared::default()
    })
    .await
}

async fn serve(shared: Shared) -> ThinkingLlama {
    let shared = Arc::new(shared);
    let state = Arc::clone(&shared);
    let app = Router::new().fallback(any(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            let shared = Arc::clone(&state);
            async move { answer(&shared, &method, uri.path(), &headers, &body) }
        },
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.ok() });
    ThinkingLlama { port, shared }
}

fn answer(
    shared: &Arc<Shared>,
    method: &Method,
    path: &str,
    headers: &HeaderMap,
    body: &Bytes,
) -> Response<Body> {
    let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let named = |name| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    shared.seen.lock().unwrap().push(Seen {
        path: path.to_owned(),
        content_type: named(header::CONTENT_TYPE),
        bearer: named(header::AUTHORIZATION),
        body,
    });
    if method == Method::GET {
        let (status, body) = if path == "/v1/gglib/models/3/detail" {
            (200, FAR_DETAIL)
        } else {
            (404, "{}")
        };
        return Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap();
    }
    if path == "/v1/chat/completions/control" {
        let said = shared.answer.lock().unwrap().clone();
        let taken = said.is_none();
        if taken {
            shared.pressed.notify_one();
        }
        return Response::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                said.unwrap_or_else(|| r#"{"success":true}"#.to_owned()),
            ))
            .unwrap();
    }
    let n = shared.replies.fetch_add(1, Ordering::SeqCst) + 1;
    let calls = n == 1 && shared.calls_first;
    reply(Arc::clone(shared), &reply_id(n), calls)
}

/// llama-server's chunk of `delta` under `id`.
fn chunk(id: &str, delta: &Value, finish: Option<&str>) -> String {
    let frame = serde_json::json!({
        "choices": [{ "delta": delta, "finish_reason": finish, "index": 0 }],
        "created": 1,
        "id": id,
        "model": "m",
        "object": "chat.completion.chunk",
    });
    format!("data: {frame}\n\n")
}

/// A reply that thinks, holds for its press, then answers (or calls
/// [`CALLED_TOOL`]), holds until it is let finish, and ends.
fn reply(shared: Arc<Shared>, id: &str, calls: bool) -> Response<Body> {
    let id = id.to_owned();
    let stream = futures_util::stream::unfold(0_u8, move |step| {
        let (shared, id) = (Arc::clone(&shared), id.clone());
        async move {
            let part = match step {
                0 => chunk(
                    &id,
                    &serde_json::json!({ "reasoning_content": "Let me think." }),
                    None,
                ),
                1 => {
                    shared.holding.notify_one();
                    let _ = tokio::time::timeout(HOLD, shared.pressed.notified()).await;
                    let delta = if calls {
                        serde_json::json!({ "tool_calls": [{ "index": 0, "id": "call-1", "type": "function",
                            "function": { "name": CALLED_TOOL, "arguments": "{\"path\":\".\"}" } }] })
                    } else {
                        serde_json::json!({ "content": "The answer" })
                    };
                    chunk(&id, &delta, None)
                }
                2 => {
                    if !calls {
                        let _ = tokio::time::timeout(HOLD, shared.finish.notified()).await;
                    }
                    let delta = if calls {
                        serde_json::json!({})
                    } else {
                        serde_json::json!({ "content": "." })
                    };
                    chunk(&id, &delta, None)
                }
                3 => chunk(
                    &id,
                    &serde_json::json!({}),
                    Some(if calls { "tool_calls" } else { "stop" }),
                ),
                4 => "data: [DONE]\n\n".to_owned(),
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
