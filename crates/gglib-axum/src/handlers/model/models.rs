//! Model handlers - CRUD operations for local models.

use axum::Json;
use axum::extract::{Path, Query, State};

use crate::error::HttpError;
use crate::state::AppState;
use gglib_app_services::LaunchExplanationDto;
use gglib_app_services::types::{
    AddModelRequest, ComponentChoices, GuiModel, ProjectorChoice, RemoveModelRequest,
    SetCapabilitiesRequest, UpdateModelRequest,
};
use gglib_core::domain::{ModelDetailDto, ModelListQuery, ModelSortBy, SortOrder};
use gglib_core::services::ImportMode;

// ─────────────────────────────────────────────────────────────────────────────
// Query-parameter struct for GET /api/models
// ─────────────────────────────────────────────────────────────────────────────

/// Flat, HTTP-friendly representation of [`ModelListQuery`].
///
/// Axum's `Query` extractor uses `serde_urlencoded`, which handles primitive
/// fields cleanly.  Multi-value lists (tags, quantizations) are expressed as
/// comma-separated strings so no extra crate is required.
///
/// Examples:
/// ```text
/// GET /api/models
/// GET /api/models?sort=latest_tg_tps&order=desc&min_speed=30
/// GET /api/models?sort=param_count&order=asc&tags=chat,code
/// GET /api/models?quantizations=Q4_K_M,Q8_0&min_params=7&max_params=70
/// ```
#[derive(Debug, Default, serde::Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub struct ModelListQueryParams {
    /// Sort field. One of `added_at` | `name` | `param_count` | `latest_tg_tps`.
    pub sort: Option<ModelSortBy>,
    /// Sort direction. One of `asc` | `desc`.
    pub order: Option<SortOrder>,
    pub min_params: Option<f64>,
    pub max_params: Option<f64>,
    pub min_context: Option<f64>,
    pub max_context: Option<f64>,
    /// Comma-separated quantization allowlist (e.g. `Q4_K_M,Q8_0`).
    pub quantizations: Option<String>,
    /// Comma-separated required tags (AND semantics, e.g. `chat,code`).
    pub tags: Option<String>,
    pub min_speed: Option<f64>,
    pub max_speed: Option<f64>,
}

impl From<ModelListQueryParams> for ModelListQuery {
    fn from(p: ModelListQueryParams) -> Self {
        Self {
            sort_by: p.sort.unwrap_or_default(),
            order: p.order.unwrap_or_default(),
            min_params: p.min_params,
            max_params: p.max_params,
            min_context: p.min_context,
            max_context: p.max_context,
            quantizations: p
                .quantizations
                .map(|s| s.split(',').map(str::to_string).collect()),
            tags: p.tags.map(|s| s.split(',').map(str::to_string).collect()),
            min_speed: p.min_speed,
            max_speed: p.max_speed,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Handlers
// ─────────────────────────────────────────────────────────────────────────────

/// List models, optionally filtered and sorted via query parameters.
pub(crate) async fn list(
    State(state): State<AppState>,
    Query(params): Query<ModelListQueryParams>,
) -> Result<Json<Vec<GuiModel>>, HttpError> {
    Ok(Json(state.models.list_with_query(params.into()).await?))
}

/// Get a single model by ID.
pub(crate) async fn get(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<GuiModel>, HttpError> {
    Ok(Json(state.models.get(id).await?))
}

/// Add a new model from a local file, with the parameter count read from it.
/// A file already in the library is a 409: the body has no way to ask for
/// the re-import `gglib model add --reimport` makes.
pub(crate) async fn add(
    State(state): State<AppState>,
    Json(req): Json<AddModelRequest>,
) -> Result<Json<GuiModel>, HttpError> {
    Ok(Json(state.models.add(req, None, ImportMode::Fresh).await?))
}

/// Update an existing model.
///
/// Registered for both `PUT` and `PATCH` (see [`crate::routes`]): every
/// field on [`UpdateModelRequest`] is optional and a no-op when omitted, and
/// `server_defaults` and `projector_path` additionally support explicit-`null`
/// clearing via double-`Option` semantics — i.e. this handler already behaves
/// like a partial update regardless of which verb the caller uses.
///
/// A `projector_path` that is not a projector file is a 400 naming the file,
/// and nothing else in the request is written.
pub(crate) async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<UpdateModelRequest>,
) -> Result<Json<GuiModel>, HttpError> {
    Ok(Json(state.models.update(id, req).await?))
}

/// Remove a model.
pub(crate) async fn remove(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<RemoveModelRequest>,
) -> Result<Json<String>, HttpError> {
    Ok(Json(state.models.remove(id, req).await?))
}

/// Get all unique tags.
pub(crate) async fn list_tags(
    State(state): State<AppState>,
) -> Result<Json<Vec<String>>, HttpError> {
    Ok(Json(state.models.list_tags().await?))
}

/// Get tags for a specific model.
pub(crate) async fn get_model_tags(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<String>>, HttpError> {
    Ok(Json(state.models.get_tags(id).await?))
}

/// Add a tag to a model.
pub(crate) async fn add_tag(
    State(state): State<AppState>,
    Path((id, tag)): Path<(i64, String)>,
) -> Result<(), HttpError> {
    state.models.add_tag(id, tag).await?;
    Ok(())
}

/// Request body for adding a tag via POST to /api/models/{id}/tags
#[derive(serde::Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub(crate) struct AddTagRequest {
    pub tag: String,
}

/// Add a tag to a model (body-based version for frontend transport).
pub(crate) async fn add_tag_body(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(request): Json<AddTagRequest>,
) -> Result<(), HttpError> {
    state.models.add_tag(id, request.tag).await?;
    Ok(())
}

/// Remove a tag from a model.
pub(crate) async fn remove_tag(
    State(state): State<AppState>,
    Path((id, tag)): Path<(i64, String)>,
) -> Result<(), HttpError> {
    state.models.remove_tag(id, tag).await?;
    Ok(())
}

/// Request body for `POST /api/models/{id}/retag`.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub(crate) struct RetagBody {
    #[serde(default)]
    pub full: bool,
}

/// Re-run capability detection over a model's stored metadata —
/// `gglib model retag` for one model.
pub(crate) async fn retag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<RetagBody>,
) -> Result<Json<gglib_app_services::types::RetagResponse>, HttpError> {
    Ok(Json(state.models.retag(id, body.full).await?))
}

/// Bring the model's files to what its repository holds now — `gglib model
/// upgrade` ([`ModelOps::queue_upgrade`]). Answers once the download is
/// queued and started, with its ID: a client follows it in the queue, and can
/// cancel it there. The `model_updated` event is sent when the model's row is
/// written, as the download completes.
///
/// 404 for a model that is not there, and for one whose repository or variant
/// the Hub does not have; 409 for one that is being served, did not come from
/// the Hub, or is being downloaded; 403 for a repository the Hub does not
/// show without a token; 429 at the Hub's rate limit.
///
/// [`ModelOps::queue_upgrade`]: gglib_app_services::ModelOps::queue_upgrade
pub(crate) async fn queue_upgrade(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<gglib_app_services::types::UpgradeQueued>, HttpError> {
    Ok(Json(state.models.queue_upgrade(id).await?))
}

pub(crate) async fn set_capabilities(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<SetCapabilitiesRequest>,
) -> Result<Json<GuiModel>, HttpError> {
    Ok(Json(state.models.set_capabilities(id, req).await?))
}

/// Get full details for a model by ID (inspect view).
///
/// Returns a [`ModelDetailDto`] containing every stored field — a superset of
/// the [`GuiModel`] returned by `GET /api/models/{id}`.  Includes raw GGUF
/// metadata, `MoE` topology, full `HuggingFace` provenance, capability flags,
/// inference defaults, and timestamps.
pub(crate) async fn detail(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ModelDetailDto>, HttpError> {
    Ok(Json(state.models.get_detail(id).await?))
}

/// The projector files the inspector's picker offers for a model: every
/// projector some model is linked to, and this model's own files that are
/// named as projectors. "None" is the picker's own entry.
pub(crate) async fn projector_choices(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<ProjectorChoice>>, HttpError> {
    Ok(Json(state.models.projector_choices(id).await?))
}

/// The files the inspector's pickers offer for an image model, one list for
/// each role its family needs: the files models of that family link in
/// that role, this model's own link included. Empty for a model that chats.
/// "None" is each picker's own entry.
pub(crate) async fn component_choices(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<ComponentChoices>>, HttpError> {
    Ok(Json(state.models.component_choices(id).await?))
}

/// Query parameters for `GET /api/models/{id}/explain`.
#[derive(Debug, Default, serde::Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub(crate) struct ExplainQueryParams {
    /// Name of a configured inference profile to apply on top of the model's
    /// own defaults. An unknown name is a 400 listing the configured ones,
    /// not a silent fall back to the unprofiled resolution.
    pub profile: Option<String>,
}

/// The launch gglib would make for a model, flag by flag, and the sampling
/// it resolves to with the layer that supplied each value.
///
/// The HTTP equivalent of `gglib model explain`. Both surfaces call
/// `ModelOps::explain`, so neither can describe a launch or a hierarchy
/// that differs from the one that runs.
pub(crate) async fn explain(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(params): Query<ExplainQueryParams>,
) -> Result<Json<LaunchExplanationDto>, HttpError> {
    Ok(Json(
        state.models.explain(id, params.profile.as_deref()).await?,
    ))
}
