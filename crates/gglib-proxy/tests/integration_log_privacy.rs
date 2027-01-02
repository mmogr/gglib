//! What a client or an engine wrote stays out of the proxy's log, at every
//! level, on each way a request goes wrong that has a case here.
//!
//! Each case sends marked text through the real `gglib_proxy::serve`, causes
//! one failure, reads the log back at every level, and looks for the mark.
//! It also looks for the line the failure writes, so a capture that caught
//! nothing fails the case and does not pass it.
//!
//! Not here: a tool call that does not match its schema and a loop the guard
//! catches, whose lines are held by what they can print (`Violation::logged`
//! and its tests, a detector's name).
//!
//! What a log line may hold is in `CONTRIBUTING.md`, "What a log line may
//! hold": ids, statuses, counts and sizes.

mod fixtures;

use axum::Router;
use axum::body::Body;
use axum::http::Response;
use axum::routing::post;
use reqwest::Client;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use std::sync::Arc;

use async_trait::async_trait;
use gglib_core::log_capture::LogCapture;
use gglib_core::{McpRepositoryError, McpServer, McpServerRepository, NewMcpServer};
use gglib_mcp::McpService;
use gglib_proxy::ServeConfig;

use fixtures::common::{spawn_mock_upstream, spawn_proxy};
use fixtures::spawn::{defaults, spawn};

const MODEL: &str = "chat-model";

/// A port nothing answers on, for a request refused before it is forwarded.
const NO_UPSTREAM: u16 = 1;

/// A stand-in llama-server that answers every chat completion and embedding
/// with `status` and `body`.
async fn upstream_answering(status: u16, body: &'static str) -> (u16, CancellationToken) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().unwrap().port();
    let answer = move || async move {
        Response::builder()
            .status(status)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap()
    };
    let app = Router::new()
        .route("/v1/chat/completions", post(answer))
        .route("/v1/embeddings", post(answer));
    let cancel = CancellationToken::new();
    let stopped = cancel.clone();
    tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(stopped.cancelled_owned())
            .await
            .ok();
    });
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    (port, cancel)
}

/// The log says `line` and holds none of `marks`.
#[track_caller]
fn assert_logged_without(log: &str, line: &str, marks: &[&str]) {
    assert!(log.contains(line), "`{line}` was not logged:\n{log}");
    for mark in marks {
        assert!(!log.contains(mark), "{mark} reached a log line:\n{log}");
    }
}

/// A request that is one JSON string: serde's error for it quotes the string.
fn double_encoded(mark: &str) -> String {
    let inner = json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": mark }],
        "input": mark,
    });
    serde_json::to_string(&inner.to_string()).unwrap()
}

async fn post_json(url: String, body: String) -> reqwest::Response {
    Client::new()
        .post(url)
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_chat_request_that_cannot_be_read_is_not_quoted() {
    let log = LogCapture::start();
    let (base, _cancel) = spawn_proxy(NO_UPSTREAM, MODEL, vec![]).await;

    let answer = post_json(
        format!("{base}/v1/chat/completions"),
        double_encoded("PROMPT-SECRET"),
    )
    .await;

    assert_eq!(answer.status(), 400);
    assert_logged_without(
        &log.text(),
        "a chat request could not be read",
        &["PROMPT-SECRET"],
    );
}

#[tokio::test]
async fn an_embeddings_request_that_cannot_be_read_is_not_quoted() {
    let log = LogCapture::start();
    let (base, _cancel) = spawn_proxy(NO_UPSTREAM, MODEL, vec!["embedding".into()]).await;

    let answer = post_json(
        format!("{base}/v1/embeddings"),
        double_encoded("INPUT-SECRET"),
    )
    .await;

    assert_eq!(answer.status(), 400);
    assert_logged_without(
        &log.text(),
        "an embeddings request could not be read",
        &["INPUT-SECRET"],
    );
}

#[tokio::test]
async fn a_json_rpc_body_that_cannot_be_read_is_not_quoted() {
    let log = LogCapture::start();
    let (base, _cancel) = spawn_proxy(NO_UPSTREAM, MODEL, vec![]).await;
    let call = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "invoke_tool", "arguments": { "text": "ARGUMENT-SECRET" } },
    });
    let body = serde_json::to_string(&call.to_string()).unwrap();

    let answer = post_json(format!("{base}/mcp"), body).await;

    assert_eq!(answer.status(), 400);
    assert_logged_without(
        &log.text(),
        "MCP: a JSON-RPC body could not be read",
        &["ARGUMENT-SECRET"],
    );
}

#[tokio::test]
async fn a_session_id_header_that_is_refused_is_not_quoted() {
    let log = LogCapture::start();
    let (base, _cancel) = spawn_proxy(NO_UPSTREAM, MODEL, vec![]).await;

    let answer = Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .header("x-gglib-session-id", "HEADER SECRET / not an id")
        .json(&json!({ "model": MODEL, "messages": [] }))
        .send()
        .await
        .unwrap();

    assert_eq!(answer.status(), 400);
    assert_logged_without(
        &log.text(),
        "a session id header was refused",
        &["HEADER SECRET"],
    );
}

/// llama-server's error for a request that does not stream, a body with an
/// `error` and one without: the client is sent it, and the log its size.
#[tokio::test]
async fn an_engines_error_body_is_not_logged_for_a_request_that_does_not_stream() {
    for body in [
        r#"{"error":{"code":500,"message":"unparsed output: BODY-SECRET","type":"server_error"}}"#,
        "BODY-SECRET, and not JSON",
    ] {
        let log = LogCapture::start();
        let (upstream, _stop) = upstream_answering(500, body).await;
        let (base, _cancel) = spawn_proxy(upstream, MODEL, vec![]).await;

        let answer = Client::new()
            .post(format!("{base}/v1/chat/completions"))
            .json(&json!({
                "model": MODEL, "stream": false,
                "messages": [{ "role": "user", "content": "PROMPT-SECRET" }],
            }))
            .send()
            .await
            .unwrap();

        assert_eq!(answer.status(), 500);
        let sent: Value = answer.json().await.unwrap();
        assert!(sent.to_string().contains("BODY-SECRET"), "{sent}");
        assert_logged_without(
            &log.text(),
            "upstream llama-server returned error",
            &["BODY-SECRET", "PROMPT-SECRET"],
        );
    }
}

/// The same error for a request that streams.
#[tokio::test]
async fn an_engines_error_body_is_not_logged_for_a_request_that_streams() {
    let log = LogCapture::start();
    let (upstream, _stop) = upstream_answering(
        500,
        r#"{"error":{"code":500,"message":"unparsed output: BODY-SECRET","type":"server_error"}}"#,
    )
    .await;
    let (base, _cancel) = spawn_proxy(upstream, MODEL, vec![]).await;

    let answer = Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .json(&json!({
            "model": MODEL, "stream": true,
            "messages": [{ "role": "user", "content": "PROMPT-SECRET" }],
        }))
        .send()
        .await
        .unwrap();
    let sent = answer.text().await.unwrap();

    assert!(sent.contains("BODY-SECRET"), "{sent}");
    assert_logged_without(
        &log.text(),
        "upstream returned error",
        &["BODY-SECRET", "PROMPT-SECRET"],
    );
}

/// A `data:` line that is not JSON ends the reply, and the log says that it
/// did without the line.
#[tokio::test]
async fn a_frame_that_is_not_json_is_not_logged() {
    let log = LogCapture::start();
    let stop = CancellationToken::new();
    let upstream = spawn_mock_upstream(
        vec![
            b"data: {\"choices\":[{\"delta\":{\"content\":\"REPLY-SECRET\"}}]}\n\n",
            b"data: { broken FRAME-SECRET }\n\n",
        ],
        stop.clone(),
    )
    .await;
    let (base, _cancel) = spawn_proxy(upstream, MODEL, vec![]).await;

    let answer = Client::new()
        .post(format!("{base}/v1/chat/completions"))
        .json(&json!({
            "model": MODEL, "stream": true,
            "messages": [{ "role": "user", "content": "PROMPT-SECRET" }],
        }))
        .send()
        .await
        .unwrap();
    let sent = answer.text().await.unwrap();

    assert!(sent.contains("REPLY-SECRET"), "{sent}");
    assert_logged_without(
        &log.text(),
        "proxy stream error",
        &["FRAME-SECRET", "REPLY-SECRET", "PROMPT-SECRET"],
    );
}

/// A JSON-RPC version that is not `2.0` is a caller's own words.
#[tokio::test]
async fn a_json_rpc_version_that_is_refused_is_not_quoted() {
    let log = LogCapture::start();
    let (base, _cancel) = spawn_proxy(NO_UPSTREAM, MODEL, vec![]).await;
    let body = json!({ "jsonrpc": "VERSION-SECRET", "id": 1, "method": "METHOD-SECRET" });

    let answer = post_json(format!("{base}/mcp"), body.to_string()).await;

    assert_eq!(answer.status(), 400);
    assert_logged_without(
        &log.text(),
        "MCP: unsupported JSON-RPC version",
        &["VERSION-SECRET", "METHOD-SECRET"],
    );
}

/// One enabled server, `srv`, whose program does not exist.
struct OneServer {
    server: McpServer,
    /// Whether a read by id fails, with words of its own in the error.
    unreadable_by_id: bool,
}

impl OneServer {
    fn that_cannot_start() -> Self {
        Self {
            server: Self::row(),
            unreadable_by_id: false,
        }
    }

    /// A server found by its name and then not read by its id: a failure
    /// that is not a failed start.
    fn that_cannot_be_read() -> Self {
        Self {
            server: Self::row(),
            unreadable_by_id: true,
        }
    }

    fn row() -> McpServer {
        let new = NewMcpServer::new_stdio("srv", "/nonexistent/gglib-no-such-server", vec![], None);
        serde_json::from_value(json!({
            "id": 1,
            "name": new.name,
            "config": new.config,
            "enabled": true,
            "allow_remote": false,
            "lifecycle": new.lifecycle,
            "env": [],
            "created_at": "2027-01-02T00:00:00Z",
            "is_valid": true,
        }))
        .unwrap()
    }
}

#[async_trait]
impl McpServerRepository for OneServer {
    async fn insert(&self, _new: NewMcpServer) -> Result<McpServer, McpRepositoryError> {
        Err(McpRepositoryError::Internal("read only".into()))
    }

    async fn get_by_id(&self, id: i64) -> Result<McpServer, McpRepositoryError> {
        if self.unreadable_by_id {
            Err(McpRepositoryError::Internal("ERROR-SECRET".into()))
        } else if id == self.server.id {
            Ok(self.server.clone())
        } else {
            Err(McpRepositoryError::NotFound(id.to_string()))
        }
    }

    async fn get_by_name(&self, name: &str) -> Result<McpServer, McpRepositoryError> {
        if name == self.server.name {
            Ok(self.server.clone())
        } else {
            Err(McpRepositoryError::NotFound(name.into()))
        }
    }

    async fn list(&self) -> Result<Vec<McpServer>, McpRepositoryError> {
        Ok(vec![self.server.clone()])
    }

    async fn update(&self, _server: &McpServer) -> Result<(), McpRepositoryError> {
        Ok(())
    }

    async fn delete(&self, _id: i64) -> Result<(), McpRepositoryError> {
        Ok(())
    }

    async fn update_last_connected(&self, _id: i64) -> Result<(), McpRepositoryError> {
        Ok(())
    }

    async fn set_allow_remote(&self, _id: i64, _allow: bool) -> Result<(), McpRepositoryError> {
        Err(McpRepositoryError::Internal("read only".into()))
    }
}

/// A tool call that fails is logged by its server. The tool's name is the
/// caller's word, checked against nothing, and its arguments are the call.
/// A server that could not be started is one line, and any other failure
/// another, which holds none of the failure's own words.
#[tokio::test]
async fn a_tool_call_that_fails_is_logged_without_its_name_or_arguments() {
    for (servers, line) in [
        (
            OneServer::that_cannot_start(),
            "MCP: a tool's server could not be started",
        ),
        (OneServer::that_cannot_be_read(), "MCP: a tool call failed"),
    ] {
        let log = LogCapture::start();
        let sent = call_a_made_up_tool(servers).await;

        assert!(
            sent.contains("isError"),
            "the call was answered as a failure: {sent}"
        );
        assert_logged_without(
            &log.text(),
            line,
            &["NAME-SECRET", "ARGUMENT-SECRET", "ERROR-SECRET"],
        );
    }
}

/// What a caller is sent for `invoke_tool` on `srv__NAME-SECRET`, through a
/// proxy whose MCP servers are `servers`.
async fn call_a_made_up_tool(servers: OneServer) -> String {
    let proxy = spawn(ServeConfig {
        mcp: Arc::new(McpService::new(Arc::new(servers))),
        ..defaults().await
    })
    .await;
    let client = Client::new();
    let opened = client
        .post(format!("{}/mcp", proxy.base))
        .json(&json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "test" },
            },
        }))
        .send()
        .await
        .unwrap();
    let session = opened.headers()["mcp-session-id"]
        .to_str()
        .unwrap()
        .to_owned();

    let answer = client
        .post(format!("{}/mcp", proxy.base))
        .header("mcp-session-id", &session)
        .json(&json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {
                "name": "invoke_tool",
                "arguments": {
                    "tool_id": "srv__NAME-SECRET",
                    "arguments": { "text": "ARGUMENT-SECRET" },
                },
            },
        }))
        .send()
        .await
        .unwrap();
    answer.text().await.unwrap()
}
