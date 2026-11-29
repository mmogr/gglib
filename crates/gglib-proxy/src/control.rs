//! `POST /v1/chat/completions/control`: a press that ends a live reply's
//! thinking, handed to the llama-server that serves the model it names.
//!
//! llama-server's own path and action (`{"id", "action": "reasoning_end"}`),
//! with the model named beside them, since this endpoint can serve two models
//! at once. The model is resolved as a chat request names it (an id, a name,
//! a name with a `:profile`), then looked up among the servers running now
//! ([`gglib_core::ports::ModelRuntimePort::list_running`]): never admitted and
//! never loaded. A press for a reply that has ended has nothing to end, and a
//! model loaded for it would be told nothing. So the press waits behind no
//! reply and takes no place in the admission queue.
//!
//! llama-server is sent the id and the action alone, and its answer is handed
//! back as it came, status and body: `{"success": true}` when the reply was
//! live and armed (`reasoning_control: true`), and `{"success": false,
//! "message": …}` when it was not. Where there is nothing to hand the press to
//! it is refused in fixed words and nothing is sent: a body that is not a
//! press, a model not running here, and a model the in-process engine serves,
//! which runs no llama-server.
//!
//! A press llama-server took is one log line and one count in the model's
//! row of the dashboard's defect counts (`thinking_wrapped_up`), where a loop
//! guard trip's are. Nothing here logs a request body or a reply's text:
//! only the model's name and the id.

use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use gglib_core::domain::RuntimeKind;
use gglib_core::request_pipeline::{ModelRoute, resolve_route, resolve_summary};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::ErrorResponse;
use crate::profiles::configured_names;
use crate::refusal;
use crate::server::{AppState, refuse_unresolved};

/// The route's path, which is llama-server's own.
pub const CONTROL_PATH: &str = "/v1/chat/completions/control";

/// The one action a press takes.
pub const REASONING_END: &str = "reasoning_end";

/// How long llama-server may take to answer a press. It answers between two
/// tokens of the reply, so a reply still reading its prompt answers late.
const ANSWER_LIMIT: Duration = Duration::from_secs(30);

/// What the route refuses a body that is not a press with.
pub(crate) const NOT_A_PRESS: &str = "A press is {\"id\": the reply's completion id, \"action\": \
     \"reasoning_end\", \"model\": the model the reply is from}, each a string that is not empty.";

/// A press, as a client sends it to this route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Press {
    /// The reply's completion id: the top-level `id` of the chunks it is
    /// streamed in.
    pub id: String,
    /// Always [`REASONING_END`].
    pub action: String,
    /// The model the reply is from, as a chat request names it.
    pub model: String,
}

impl Press {
    /// A press that ends the thinking of reply `id`, from `model`.
    #[must_use]
    pub fn reasoning_end(id: &str, model: &str) -> Self {
        Self {
            id: id.to_owned(),
            action: REASONING_END.to_owned(),
            model: model.to_owned(),
        }
    }

    /// The press `body` is, when it is one.
    fn read(body: &[u8]) -> Option<Self> {
        let press: Self = serde_json::from_slice(body).ok()?;
        let filled = !press.id.is_empty() && !press.model.is_empty();
        (filled && press.action == REASONING_END).then_some(press)
    }
}

/// What llama-server is sent: the id and the action, and no model, which a
/// server serving one model does not read.
#[derive(Serialize)]
struct Forwarded<'a> {
    id: &'a str,
    action: &'a str,
}

/// `POST /v1/chat/completions/control`.
pub(crate) async fn control(
    State(state): State<AppState>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return crate::body_limit::rejected(&rejection),
    };
    let Some(press) = Press::read(&body) else {
        return refusal::invalid(NOT_A_PRESS);
    };
    let (port, model) = match server_of(&state, &press.model).await {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    let (answer, taken) = hand_over(&state.client, port, &press).await;
    if taken {
        tracing::info!(model = %model, id = %press.id, "a person wrapped up a reply's thinking");
        state.dashboard.metrics.record_thinking_wrapped_up(&model);
    } else {
        tracing::debug!(model = %model, id = %press.id, "a press to end a reply's thinking was not taken");
    }
    answer
}

/// The port of the llama-server running the model `named`, as a chat request
/// would name it, and the model's name, or the refusal when there is none.
async fn server_of(state: &AppState, named: &str) -> Result<(u16, String), Response> {
    let settings = state.settings.get().await;
    let profiles = settings.inference_profiles.as_deref().unwrap_or_default();
    let catalog = state.catalog_port.as_ref();
    let name = match resolve_route(named, profiles, catalog).await {
        ModelRoute::Bare(model) | ModelRoute::Profiled { model, .. } => model,
        ModelRoute::ProfileNotFound { requested, suffix } => {
            let listed = configured_names(profiles);
            let answer = ErrorResponse::profile_not_found(requested, suffix, listed.as_deref());
            return Err((StatusCode::NOT_FOUND, axum::Json(answer)).into_response());
        }
    };
    let model = resolve_summary(catalog, name)
        .await
        .map_err(|e| refuse_unresolved(name, e))?;
    let runtime = state.runtime_port.as_ref();
    let running = runtime.list_running().await;
    let listed = running
        .iter()
        .find(|server| server.model_id == i64::from(model.id));
    if let Some(server) = listed.filter(|server| server.runtime == RuntimeKind::Llama) {
        return Ok((server.port, model.name));
    }
    // A model served with no server listed for it is the in-process
    // engine's: the runtime names it as the one it serves. One listed on
    // another program (an image model's sd-server) writes no thinking.
    let in_process = listed.is_none()
        && runtime
            .current_model()
            .await
            .is_some_and(|serving| serving.model_id == model.id);
    Err(if in_process {
        refusal::error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            "cannot_wrap_up",
            format!(
                "Model '{}' runs in gglib's own engine, which cannot end a reply's thinking.",
                model.name
            ),
        )
    } else {
        refusal::error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            "model_not_running",
            format!(
                "Model '{}' is not running here, so no reply of it is thinking. A press never \
                 loads a model.",
                model.name
            ),
        )
    })
}

/// Send the press to the llama-server on `port`: the answer to give, as it
/// answered, and whether it took the press (200 `{"success": true}`).
async fn hand_over(client: &reqwest::Client, port: u16, press: &Press) -> (Response, bool) {
    let forwarded = Forwarded {
        id: &press.id,
        action: &press.action,
    };
    let sent = client
        .post(format!("http://127.0.0.1:{port}{CONTROL_PATH}"))
        .json(&forwarded)
        .timeout(ANSWER_LIMIT)
        .send()
        .await;
    let Ok(answer) = sent else {
        let words = "The model's server could not be reached to end its thinking.";
        return (upstream_failed(words), false);
    };
    let status = answer.status();
    let Ok(bytes) = answer.bytes().await else {
        let words = "The model's server broke off its answer to the press.";
        return (upstream_failed(words), false);
    };
    let Ok(said) = serde_json::from_slice::<Value>(&bytes) else {
        let words = "The model's server answered the press with something not JSON.";
        return (upstream_failed(words), false);
    };
    let taken = status.is_success() && said.get("success") == Some(&Value::Bool(true));
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() =
        StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/json"),
    );
    (response, taken)
}

/// 502 `upstream_error`, in `message`'s fixed words.
fn upstream_failed(message: &str) -> Response {
    refusal::error(
        StatusCode::BAD_GATEWAY,
        "server_error",
        "upstream_error",
        message,
    )
}
