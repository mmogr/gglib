//! Verification handlers - model integrity and updates.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};

use crate::error::HttpError;
use crate::state::AppState;
use gglib_core::Model;
use gglib_core::ports::AppEventEmitter;
use gglib_core::services::{RepairStarted, UpdateCheck, VerificationReport};

/// Response from verify endpoint.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub(crate) struct VerifyResponse {
    pub report: VerificationReport,
}

/// Request body for repair endpoint.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub(crate) struct RepairRequest {
    /// Optional list of shard indices to repair. If None, repairs all corrupt shards.
    pub shards: Option<Vec<usize>>,
}

/// The model a verification route is asked about, whose name its logs and
/// events carry.
///
/// # Errors
///
/// 404 when no model has that id.
async fn model_named(state: &AppState, id: i64) -> Result<Model, HttpError> {
    state
        .core
        .models()
        .get_by_id(id)
        .await?
        .ok_or_else(|| HttpError::NotFound(format!("Model with ID {id} not found")))
}

/// Verify model integrity.
///
/// POST /api/models/{id}/verify
///
/// This endpoint streams progress via SSE and returns a verification report.
/// Clients should subscribe to SSE events to receive real-time progress updates.
pub(crate) async fn verify(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<VerifyResponse>, HttpError> {
    let model = model_named(&state, id).await?;

    tracing::info!(
        target: "gglib.verification",
        model_id = id,
        model_name = %model.name,
        "Starting model verification",
    );

    // Start verification
    let (mut progress_rx, handle) = state
        .core
        .verification()
        .verify_model_integrity(id)
        .await
        .map_err(|e| HttpError::Internal(format!("Failed to start verification: {e}")))?;

    // Stream progress via SSE
    while let Some(progress) = progress_rx.recv().await {
        // Extract progress information from shard_progress
        let (bytes_processed, total_bytes) = match &progress.shard_progress {
            gglib_core::services::ShardProgress::Hashing {
                bytes_processed,
                total_bytes,
                ..
            } => (*bytes_processed, *total_bytes),
            _ => continue, // Skip non-hashing progress updates
        };

        tracing::debug!(
            target: "gglib.verification",
            model_id = id,
            shard_index = progress.shard_index,
            bytes_processed = bytes_processed,
            total_bytes = total_bytes,
            "Verification progress",
        );

        // Emit progress event via SSE, the file named by what it is
        let event = gglib_core::events::AppEvent::VerificationProgress {
            model_id: id,
            model_name: model.name.clone(),
            shard_name: progress.kind.label(),
            bytes_processed,
            total_bytes,
        };
        state.sse.emit(event);
    }

    // Wait for verification to complete
    let report = handle
        .await
        .map_err(|e| HttpError::Internal(format!("Verification task failed: {e}")))?
        .map_err(|e| HttpError::Internal(format!("Verification failed: {e}")))?;

    tracing::info!(
        target: "gglib.verification",
        model_id = id,
        overall_health = ?report.overall_health,
        total_shards = report.shards.len(),
        "Verification complete",
    );

    // Emit completion event
    let completion_event = gglib_core::events::AppEvent::VerificationComplete {
        model_id: id,
        model_name: model.name,
        overall_health: report.overall_health.clone(),
    };
    state.sse.emit(completion_event);

    Ok(Json(VerifyResponse { report }))
}

/// The model's update check ([`ModelOps::check_update`]): its files
/// compared with what its repository holds now, served as it is.
///
/// GET /api/models/{id}/updates
///
/// 404 for a model that is not there, and for one whose repository or
/// variant the Hub does not have; 409 for one that did not come from the
/// Hub; 403 for a gated repository; 429 at the Hub's rate limit.
///
/// [`ModelOps::check_update`]: gglib_app_services::ModelOps::check_update
pub(crate) async fn check_updates(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<UpdateCheck>, HttpError> {
    // Asked first, so the 404 is in the words of the other verification
    // routes.
    let model = model_named(&state, id).await?;
    tracing::info!(
        target: "gglib.verification",
        model_id = id,
        model_name = %model.name,
        "Checking for updates",
    );
    let check = state.models.check_update(id).await?;
    tracing::info!(
        target: "gglib.verification",
        model_id = id,
        up_to_date = check.up_to_date,
        "Update check complete",
    );
    Ok(Json(check))
}

/// Repair model by re-downloading corrupt shards.
///
/// POST /api/models/{id}/repair
///
/// Answers once the unhealthy files are deleted and their download is queued
/// and started: the download's ID, and the files it is to bring back. A
/// client follows the download in the queue, as it does one it queued.
pub(crate) async fn repair(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<RepairRequest>,
) -> Result<Json<RepairStarted>, HttpError> {
    let model = model_named(&state, id).await?;

    tracing::info!(
        target: "gglib.verification",
        model_id = id,
        model_name = %model.name,
        shards = ?req.shards,
        "Starting model repair",
    );

    // Repair model
    let started = state
        .core
        .verification()
        .repair_model(id, req.shards)
        .await
        .map_err(|e| HttpError::Internal(format!("Failed to repair model: {e}")))?;

    tracing::info!(
        target: "gglib.verification",
        model_id = id,
        download = %started.id,
        files = started.files.len(),
        "Repair initiated successfully",
    );

    Ok(Json(started))
}

#[cfg(test)]
#[path = "verification_tests.rs"]
mod tests;
