#![doc = include_str!("README.md")]

use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, Sse};
use futures_util::stream::Stream;
use gglib_core::contracts::http::MAX_BODY_BYTES;
use gglib_core::domain::runs::{RunInfo, RunKind, RunList};
use gglib_core::ports::{RunScope, RunsPort};
use serde::Deserialize;
use serde_json::Value;
use std::convert::Infallible;

use crate::error::HttpError;
use crate::state::AppState;

/// This door is the daemon's own, so every call is this machine's.
const SCOPE: RunScope = RunScope::Local;

/// A request the route could not read, answered as `invalid_request`.
fn invalid(message: String) -> HttpError {
    HttpError::Coded {
        status: StatusCode::BAD_REQUEST,
        code: "invalid_request",
        message,
    }
}

/// A body the route could not read: one over the route's limit answered
/// with the proxy's code for it, and any other as [`invalid`].
fn unreadable(rejection: &JsonRejection) -> HttpError {
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return HttpError::Coded {
            status: StatusCode::PAYLOAD_TOO_LARGE,
            code: "request_too_large",
            message: format!(
                "The request body is over the {} MiB limit.",
                MAX_BODY_BYTES >> 20
            ),
        };
    }
    invalid(rejection.body_text())
}

#[derive(Deserialize)]
pub(crate) struct PutQuery {
    /// `agent` starts an agent run; absent, a chat run.
    #[serde(default)]
    kind: Option<RunKind>,
    /// Read only to be refused with `kind=agent`, whose request says
    /// `draw` in its body, as the proxy's door refuses it.
    #[serde(default)]
    draw: bool,
    /// As `draw`: an agent request names its image model in its body.
    #[serde(default)]
    image_model: Option<u32>,
}

/// `PUT /api/runs/{id}`: start a chat run with the body as its request, or
/// answer with the run that already has the id. 201 new, 200 existing.
/// With `?kind=agent` the body is this machine's turn on one of its chats
/// ([`LocalTurn`](gglib_core::domain::hub_chats::LocalTurn)), and the run is
/// the agent loop, on the model, tools and limits the chat's settings save.
pub(crate) async fn put(
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Result<Query<PutQuery>, QueryRejection>,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<(StatusCode, Json<RunInfo>), HttpError> {
    let Query(query) = query.map_err(|e| invalid(e.body_text()))?;
    let Json(body) = body.map_err(|e| unreadable(&e))?;
    let created = match query.kind {
        Some(RunKind::Agent) if query.draw || query.image_model.is_some() => {
            return Err(invalid(gglib_proxy::runs::AGENT_DRAW_IN_QUERY.to_owned()));
        }
        Some(RunKind::Agent) => {
            crate::handlers::agent::hub_turn::start_local(&state, &id, body).await?
        }
        Some(RunKind::Chat) | None => state.runs.create(SCOPE, &id, body)?,
    };
    let status = if created.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(created.info)))
}

/// `GET /api/runs`: every run, newest first.
pub(crate) async fn list(State(state): State<AppState>) -> Json<RunList> {
    Json(state.runs.list(&SCOPE))
}

/// `GET /api/runs/{id}`.
pub(crate) async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RunInfo>, HttpError> {
    Ok(Json(state.runs.get(&SCOPE, &id)?))
}

/// `POST /api/runs/{id}/cancel`: idempotent.
pub(crate) async fn cancel(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RunInfo>, HttpError> {
    Ok(Json(state.runs.cancel(&SCOPE, &id)?))
}

/// `POST /api/runs/{id}/wrap-up`: asks the run to end its model's thinking,
/// and answers it as it stands, as cancel does.
pub(crate) async fn wrap_up(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RunInfo>, HttpError> {
    Ok(Json(state.runs.wrap_up(&SCOPE, &id)?))
}

#[derive(Deserialize)]
pub(crate) struct EventsQuery {
    /// The last event the client has; 0 for all of them.
    #[serde(default)]
    after: u32,
}

/// `GET /api/runs/{id}/events?after=N`: see [`gglib_proxy::runs::sse`].
pub(crate) async fn events(
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>> + Send + 'static>, HttpError> {
    let Query(query) = query.map_err(|e| invalid(e.body_text()))?;
    let events = state.runs.events(&SCOPE, &id, query.after)?;
    Ok(gglib_proxy::runs::sse::stream(
        events,
        state.daemon_shutdown.clone(),
    ))
}
