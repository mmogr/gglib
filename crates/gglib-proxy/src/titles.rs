//! `POST /v1/gglib/titles`: a title for the chat its first questions start.
//!
//! The request and the rule that judges the reply are core's
//! ([`gglib_core::domain::title`]). The model is asked by a chat completion of
//! the proxy's own ([`complete_chat`]), so it is resolved, admitted, queued
//! and counted as every chat's is, and a refusal is that one's, unchanged.
//!
//! Questions that hold too little to name are answered with no title, and no
//! model is asked or loaded. Nothing is stored: the caller keeps the title.

use axum::Json;
use axum::body::to_bytes;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use gglib_core::domain::title;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::refusal;
use crate::server::{AppState, Asker, complete_chat};

/// The route's path.
pub const TITLES_PATH: &str = "/v1/gglib/titles";

/// What the route refuses a body that is not a title request with.
const NOT_A_TITLE_REQUEST: &str = "A title request is {\"model\": the model to ask, \
     \"questions\": the chat's questions as text, from its first}, and no other key.";

/// A chat to name, as a client sends it to this route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TitleRequest {
    /// The model to ask, as a chat request names it.
    pub model: String,
    /// What the person asked in the chat, as text, from its first question.
    pub questions: Vec<String>,
}

/// The route's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleAnswer {
    /// The chat's title: `null` when the questions hold too little to name,
    /// or the model's reply was not a title.
    pub title: Option<String>,
}

/// `POST /v1/gglib/titles`.
pub(crate) async fn titles(
    State(state): State<AppState>,
    mut headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return crate::body_limit::rejected(&rejection),
    };
    let Ok(TitleRequest { model, questions }) = serde_json::from_slice(&body) else {
        return refusal::invalid(NOT_A_TITLE_REQUEST);
    };
    let Some(mut fields) = title::request(&questions) else {
        return Json(TitleAnswer { title: None }).into_response();
    };
    fields.insert("model".to_owned(), Value::String(model));
    // A title is no turn of the caller's chat: under the chat's session id
    // its prompt would be saved over the chat's own in the slot cache.
    headers.remove("x-gglib-session-id");
    let asked = Bytes::from(Value::Object(fields).to_string());

    let answer = complete_chat(&state, &headers, asked, Asker::Proxy).await;
    if !answer.status().is_success() {
        return answer;
    }
    // Unbounded because the answer is in memory already: one that does not
    // stream is read whole before it is given.
    let Ok(reply) = to_bytes(answer.into_body(), usize::MAX).await else {
        return refusal::internal("The model's reply could not be read.");
    };
    Json(TitleAnswer {
        title: title::accept(&text_of(&reply)),
    })
    .into_response()
}

/// The text of a chat completion's reply: empty when it has none. A reply
/// cut off at its token cap is read without its last line, which is not
/// whole: half a title is not one.
fn text_of(reply: &[u8]) -> String {
    let Ok(reply) = serde_json::from_slice::<Value>(reply) else {
        return String::new();
    };
    let text = reply
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let cut_off = reply.pointer("/choices/0/finish_reason") == Some(&Value::from("length"));
    if cut_off {
        text.rsplit_once('\n').map_or("", |(whole, _)| whole)
    } else {
        text
    }
    .to_owned()
}

#[cfg(test)]
#[path = "titles_tests.rs"]
mod titles_tests;
