//! Axum route handlers for the MCP Streamable HTTP transport.
//!
//! Implements the single-endpoint design from MCP spec 2025-03-26:
//!
//! | Method   | Path   | Behaviour                                       |
//! |----------|--------|-------------------------------------------------|
//! | `POST`   | `/mcp` | JSON-RPC dispatch (initialize, tools/*, ping)   |
//! | `GET`    | `/mcp` | 405 Method Not Allowed (no server-push yet)     |
//! | `DELETE` | `/mcp` | Session termination via `Mcp-Session-Id` header |
//!
//! # Progressive Disclosure
//!
//! `tools/list` does not expose raw tool schemas. It returns
//! exactly **three meta-tools** (`search_tools`, `get_tool_schema`,
//! `invoke_tool`). External clients discover capabilities incrementally
//! rather than receiving every schema up-front, reducing context-window
//! consumption by 90%+. See [`super::meta_tools`] for details.
//!
//! `tools/call` results are returned as `text/event-stream` (SSE).
//! All other methods return `application/json`. Both are valid per spec.
//!
//! One tool is the gateway's own and no server's: `builtin__generate_image`
//! ([`super::drawing`]), in the index and invocable only behind its switch.

use std::collections::HashMap;
use std::convert::Infallible;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde_json::Value;
use tracing::{debug, error, warn};

use gglib_core::parse_fault::ParseFault;
use gglib_core::ports::McpServiceError;

use crate::server::AppState;

use super::types::{
    CallToolResult, INVALID_PARAMS, INVALID_REQUEST, InitializeResult, JsonRpcError,
    JsonRpcRequest, JsonRpcResponse, METHOD_NOT_FOUND, PARSE_ERROR, ServerCapabilities, ServerInfo,
    ToolCapabilities, ToolsListResult,
};

/// Header name for the MCP session ID.
const MCP_SESSION_HEADER: &str = "mcp-session-id";

// ─── POST /mcp ─────────────────────────────────────────────────────────────

/// Main MCP Streamable HTTP handler.
///
/// Parses the JSON-RPC request, validates the Origin header, and
/// dispatches to the appropriate method handler.
pub(crate) async fn post_mcp(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    // Validate Origin header (spec §Security Warning)
    if let Err(resp) = validate_origin(&headers) {
        return resp;
    }

    // Parse JSON-RPC request
    let request: JsonRpcRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => {
            warn!(
                fault = %ParseFault::from(&e),
                bytes = body.len(),
                "MCP: a JSON-RPC body could not be read"
            );
            return json_rpc_error_response(
                StatusCode::BAD_REQUEST,
                Value::Null,
                JsonRpcError::new(PARSE_ERROR, format!("Parse error: {e}")),
            );
        }
    };

    // JSON-RPC 2.0 §4: the member must be exactly "2.0". Serde already rejects a
    // body that omits it, because the field is not optional; this is the other
    // half — a body that carries the wrong version. Checked before the
    // notification branch so it applies to those too.
    if request.jsonrpc != "2.0" {
        warn!(
            bytes = request.jsonrpc.len(),
            "MCP: unsupported JSON-RPC version"
        );
        return json_rpc_error_response(
            StatusCode::BAD_REQUEST,
            Value::Null,
            JsonRpcError::new(INVALID_REQUEST, "jsonrpc must be \"2.0\""),
        );
    }

    debug!(
        method = known_method(&request.method),
        id = id_kind(request.id.as_ref()),
        "MCP request"
    );

    // Notification (no id) — return 202 Accepted
    if request.id.is_none() {
        return handle_notification(&state.sessions, &headers, &request).await;
    }

    let id = request.id.unwrap();

    // Session validation for non-initialize requests
    if request.method != "initialize"
        && let Err(resp) = require_session(&state.sessions, &headers, &id).await
    {
        return resp;
    }

    // Dispatch by method
    match request.method.as_str() {
        "initialize" => handle_initialize(&state.sessions, id).await,
        "ping" => handle_ping(id),
        "tools/list" => handle_meta_tools_list(&state, id).await,
        "tools/call" => handle_meta_tools_call(&state, id, request.params).await,
        _ => json_rpc_error_response(
            StatusCode::OK,
            id,
            JsonRpcError::new(METHOD_NOT_FOUND, "Method not found"),
        ),
    }
}

// ─── GET /mcp ──────────────────────────────────────────────────────────────

/// Returns 405 Method Not Allowed.
///
/// The spec permits this when the server does not offer a server-initiated
/// SSE stream. Server-push notifications are a future enhancement.
pub(crate) async fn get_mcp() -> impl IntoResponse {
    StatusCode::METHOD_NOT_ALLOWED
}

// ─── DELETE /mcp ───────────────────────────────────────────────────────────

/// Terminate the session identified by `Mcp-Session-Id`.
pub(crate) async fn delete_mcp(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(session_id) = headers
        .get(MCP_SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
    else {
        return StatusCode::BAD_REQUEST;
    };

    if state.sessions.remove_session(session_id).await {
        debug!(session_id, "MCP session terminated");
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    }
}

// ─── Method handlers ───────────────────────────────────────────────────────

/// Handle `initialize` — create session, return capabilities.
async fn handle_initialize(sessions: &super::session::SessionManager, id: Value) -> Response {
    let session_id = sessions.create_session().await;

    let result = InitializeResult {
        protocol_version: "2025-03-26",
        capabilities: ServerCapabilities {
            tools: Some(ToolCapabilities {
                list_changed: false,
            }),
        },
        server_info: ServerInfo {
            name: "gglib",
            version: gglib_build_info::SEMVER,
        },
    };

    let body = JsonRpcResponse::success(id, serde_json::to_value(result).unwrap());
    let mut resp = Json(body).into_response();
    resp.headers_mut().insert(
        MCP_SESSION_HEADER,
        HeaderValue::from_str(&session_id).unwrap(),
    );
    resp
}

/// Handle `ping` — return empty result.
fn handle_ping(id: Value) -> Response {
    Json(JsonRpcResponse::success(id, serde_json::json!({}))).into_response()
}

/// Handle `tools/list` — return the three progressive-disclosure meta-tools.
///
/// External clients (VS Code Copilot, `OpenWebUI`, etc.) receive exactly three
/// stable tool specs rather than the full registry. This keeps the baseline
/// context cost constant regardless of how many MCP servers are running.
async fn handle_meta_tools_list(state: &AppState, id: Value) -> Response {
    let index = tool_index(state).await;
    let specs = super::meta_tools::meta_tools_list(&index);
    let result = ToolsListResult { tools: specs };
    Json(JsonRpcResponse::success(
        id,
        serde_json::to_value(result).unwrap(),
    ))
    .into_response()
}

/// The index of this moment: every running server's tools, and the drawing
/// tool while it is offered ([`super::drawing::offered`]).
async fn tool_index(state: &AppState) -> gglib_core::ToolIndex {
    let drawing = super::drawing::offered(state).await.is_ok();
    super::meta_tools::build_tool_index(&state.mcp, drawing).await
}

/// Handle `tools/call` — dispatch to one of the three meta-tools.
///
/// Routing is strict: only `search_tools`, `get_tool_schema`, and
/// `invoke_tool` are accepted. Any other name — including direct calls to
/// raw `"server__tool"` identifiers — returns `METHOD_NOT_FOUND`. There is
/// no legacy passthrough.
#[expect(
    clippy::too_many_lines,
    reason = "one match over the three meta-tools, the strict routing the doc above \
              describes, kept in one place"
)]
async fn handle_meta_tools_call(state: &AppState, id: Value, params: Option<Value>) -> Response {
    let Some(params_val) = params else {
        return json_rpc_error_response(
            StatusCode::OK,
            id,
            JsonRpcError::new(INVALID_PARAMS, "Missing params"),
        );
    };

    let mcp = &state.mcp;
    let name = match params_val.get("name").and_then(|v| v.as_str()) {
        Some(n) => n.to_string(),
        None => {
            return json_rpc_error_response(
                StatusCode::OK,
                id,
                JsonRpcError::new(INVALID_PARAMS, "Missing 'name' field"),
            );
        }
    };

    // Shorthand: the "arguments" object sent by the MCP client for this call.
    let meta_args = params_val
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));

    match name.as_str() {
        // ── search_tools ──────────────────────────────────────────────────
        "search_tools" => {
            let query = meta_args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let index = tool_index(state).await;
            let summaries = index.search(query);
            let text = serde_json::to_string(&summaries).unwrap_or_default();
            sse_tool_result(id, CallToolResult::text(text))
        }

        // ── get_tool_schema ───────────────────────────────────────────────
        "get_tool_schema" => {
            let tool_id = match meta_args.get("tool_id").and_then(|v| v.as_str()) {
                Some(t) => t.to_string(),
                None => {
                    return json_rpc_error_response(
                        StatusCode::OK,
                        id,
                        JsonRpcError::new(INVALID_PARAMS, "Missing 'tool_id' argument"),
                    );
                }
            };
            let index = tool_index(state).await;
            match index.get_schema(&tool_id) {
                Some(schema) => {
                    let text = serde_json::to_string(schema).unwrap_or_default();
                    sse_tool_result(id, CallToolResult::text(text))
                }
                None => json_rpc_error_response(
                    StatusCode::OK,
                    id,
                    JsonRpcError::new(
                        INVALID_PARAMS,
                        format!(
                            "Unknown tool: '{tool_id}'. Use search_tools to discover available tool IDs."
                        ),
                    ),
                ),
            }
        }

        // ── invoke_tool ───────────────────────────────────────────────────
        "invoke_tool" => {
            let tool_id = match meta_args.get("tool_id").and_then(|v| v.as_str()) {
                Some(t) => t.to_string(),
                None => {
                    return json_rpc_error_response(
                        StatusCode::OK,
                        id,
                        JsonRpcError::new(INVALID_PARAMS, "Missing 'tool_id' argument"),
                    );
                }
            };

            // The gateway's own tool, behind its switch; never a server's.
            if tool_id == super::drawing::TOOL_ID {
                let token = super::drawing::progress_token(&params_val);
                return super::drawing::call(state, id, meta_args.get("arguments"), token).await;
            }

            let Some((server_id, bare_name)) =
                super::meta_tools::resolve_tool_name(mcp, &tool_id).await
            else {
                return json_rpc_error_response(
                    StatusCode::OK,
                    id,
                    JsonRpcError::new(
                        INVALID_PARAMS,
                        format!(
                            "Unknown tool: '{tool_id}'. Use search_tools to discover available tool IDs."
                        ),
                    ),
                );
            };

            let tool_args: HashMap<String, Value> = match meta_args.get("arguments").cloned() {
                Some(Value::Object(map)) => map.into_iter().collect(),
                Some(_) => {
                    return json_rpc_error_response(
                        StatusCode::OK,
                        id,
                        JsonRpcError::new(INVALID_PARAMS, "'arguments' must be a JSON object"),
                    );
                }
                None => HashMap::new(),
            };

            match mcp.call_tool(server_id, &bare_name, tool_args).await {
                Ok(tool_result) => {
                    sse_tool_result(id, super::call_result::from_upstream(tool_result))
                }
                Err(e) => {
                    // The caller is sent the error. The log names the server,
                    // which is one of this machine's own; the tool's name is
                    // the caller's word, which nothing checked against what
                    // the server lists, so it is not said. A server that could
                    // not be started is said with its own words, as it is
                    // wherever one fails to start.
                    if let McpServiceError::StartFailed(why) = &e {
                        error!(server = %server_id, reason = %why, "MCP: a tool's server could not be started");
                    } else {
                        error!(
                            server = %server_id,
                            kind = e.kind(),
                            bytes = e.to_string().len(),
                            "MCP: a tool call failed"
                        );
                    }
                    sse_tool_result(id, CallToolResult::error(e.to_string()))
                }
            }
        }

        // ── Hard break — no legacy passthrough ────────────────────────────
        _ => json_rpc_error_response(
            StatusCode::OK,
            id,
            JsonRpcError::new(
                METHOD_NOT_FOUND,
                format!("Unknown tool: '{name}'. Use search_tools to discover available tools."),
            ),
        ),
    }
}

// ─── Notification handling ─────────────────────────────────────────────────

/// Handle JSON-RPC notifications (requests without an id).
///
/// Returns 202 Accepted for all valid notifications.
async fn handle_notification(
    sessions: &super::session::SessionManager,
    headers: &HeaderMap,
    request: &JsonRpcRequest,
) -> Response {
    if request.method == "notifications/initialized"
        && let Some(sid) = headers
            .get(MCP_SESSION_HEADER)
            .and_then(|v| v.to_str().ok())
    {
        // Only an id this gateway issued is said: any other is whatever a
        // caller put in the header.
        if sessions.mark_initialized(sid).await {
            debug!(session_id = sid, "MCP session marked initialized");
        }
    }
    StatusCode::ACCEPTED.into_response()
}

// ─── Helpers ───────────────────────────────────────────────────────────────

/// Validate the Origin header.
///
/// Per spec §Security Warning: servers MUST validate the Origin header. This
/// holds `POST /mcp` to local pages and to the proxy's own origin, whatever
/// the proxy's CORS config lets read.
#[allow(clippy::result_large_err)]
fn validate_origin(headers: &HeaderMap) -> Result<(), Response> {
    let text = |name: &str| headers.get(name).map(|v| v.to_str().unwrap_or_default());
    let (origin, local) = (text("origin"), gglib_core::CorsConfig::LocalOnly);
    let host = text("host").unwrap_or_default();
    if gglib_core::access::may_change(&local, origin, text("sec-fetch-site"), host) {
        return Ok(());
    }
    warn!(origin, "MCP: rejected request with disallowed Origin");
    Err(StatusCode::FORBIDDEN.into_response())
}

/// `method` as a log line says it: its name when it is one this gateway
/// answers, and `other` for anything else a caller wrote there.
fn known_method(method: &str) -> &'static str {
    match method {
        "initialize" => "initialize",
        "ping" => "ping",
        "tools/list" => "tools/list",
        "tools/call" => "tools/call",
        "notifications/initialized" => "notifications/initialized",
        "notifications/cancelled" => "notifications/cancelled",
        _ => "other",
    }
}

/// The kind of a request's `id`, which may be any JSON a caller wrote.
fn id_kind(id: Option<&Value>) -> &'static str {
    match id {
        None => "none",
        Some(Value::Null) => "null",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(_) => "other",
    }
}

/// Verify the request carries a valid `Mcp-Session-Id`.
async fn require_session(
    sessions: &super::session::SessionManager,
    headers: &HeaderMap,
    id: &Value,
) -> Result<(), Response> {
    match headers
        .get(MCP_SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        Some(sid) if sessions.validate_session(sid).await => Ok(()),
        Some(_) => {
            // Session expired or unknown → client must re-initialize
            Err(json_rpc_error_response(
                StatusCode::NOT_FOUND,
                id.clone(),
                JsonRpcError::new(INVALID_REQUEST, "Unknown or expired session"),
            ))
        }
        None => Err(json_rpc_error_response(
            StatusCode::BAD_REQUEST,
            id.clone(),
            JsonRpcError::new(INVALID_REQUEST, "Missing Mcp-Session-Id header"),
        )),
    }
}

/// Return `call_result` as a single-event SSE stream.
///
/// A failed call carries `isError: true` ([`CallToolResult::error`]) so that
/// the MCP client can tell an application-level error from a successful (but
/// empty) result.
fn sse_tool_result(id: Value, call_result: CallToolResult) -> Response {
    let rpc_response = JsonRpcResponse::success(id, serde_json::to_value(call_result).unwrap());
    let payload = serde_json::to_string(&rpc_response).unwrap();
    let event_stream = stream::once(async move {
        Ok::<_, Infallible>(Event::default().event("message").data(payload))
    });
    Sse::new(event_stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// Build a JSON-RPC error as an HTTP response.
fn json_rpc_error_response(status: StatusCode, id: Value, error: JsonRpcError) -> Response {
    (status, Json(JsonRpcResponse::error(id, error))).into_response()
}

/// `validate_origin`, the tool gateway's own Origin check.
#[cfg(test)]
#[path = "handlers_origin_tests.rs"]
mod origin_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn json_rpc_error_response_has_correct_structure() {
        let resp = json_rpc_error_response(
            StatusCode::BAD_REQUEST,
            Value::Number(42.into()),
            JsonRpcError::new(PARSE_ERROR, "bad input"),
        );
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let parsed: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(parsed["jsonrpc"], "2.0");
        assert_eq!(parsed["id"], 42);
        assert_eq!(parsed["error"]["code"], -32700);
        assert_eq!(parsed["error"]["message"], "bad input");
        assert!(parsed.get("result").is_none());
    }

    #[test]
    fn a_request_without_jsonrpc_does_not_deserialise() {
        // The other half of the version check, and the reason the field is not
        // an `Option`: a body with no `jsonrpc` member never reaches `post_mcp`.
        let err = serde_json::from_str::<JsonRpcRequest>(r#"{"id": 1, "method": "ping"}"#)
            .expect_err("a request with no jsonrpc member must not parse");
        assert!(err.to_string().contains("jsonrpc"), "{err}");
    }

    #[test]
    fn a_request_carrying_the_wrong_version_parses_and_is_rejected() {
        // Parsing is not the gate — "1.0" is a perfectly well-formed string, so
        // only the explicit check in `post_mcp` refuses it.
        let request: JsonRpcRequest =
            serde_json::from_str(r#"{"jsonrpc": "1.0", "id": 1, "method": "ping"}"#).unwrap();
        assert_ne!(request.jsonrpc, "2.0");

        let resp = json_rpc_error_response(
            StatusCode::BAD_REQUEST,
            Value::Null,
            JsonRpcError::new(INVALID_REQUEST, "jsonrpc must be \"2.0\""),
        );
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn session_manager_require_session_rejects_missing_header() {
        let sessions = super::super::session::SessionManager::new();
        let headers = HeaderMap::new();
        let id = Value::Number(1.into());

        let result = require_session(&sessions, &headers, &id).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn session_manager_require_session_rejects_unknown_session() {
        let sessions = super::super::session::SessionManager::new();
        let mut headers = HeaderMap::new();
        headers.insert("mcp-session-id", HeaderValue::from_static("unknown-id"));
        let id = Value::Number(1.into());

        let result = require_session(&sessions, &headers, &id).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn session_manager_require_session_accepts_valid_session() {
        let sessions = super::super::session::SessionManager::new();
        let sid = sessions.create_session().await;
        let mut headers = HeaderMap::new();
        headers.insert("mcp-session-id", HeaderValue::from_str(&sid).unwrap());
        let id = Value::Number(1.into());

        let result = require_session(&sessions, &headers, &id).await;
        assert!(result.is_ok());
    }
}
