//! What a launch needs on disk: checked by `ResidentSet::admit` before the
//! request joins the queue, so a refusal displaces nothing, and again by the
//! launch once the model it displaces is stopped. Its engine, known not to
//! work, is refused there too.

use std::path::Path;

use gglib_core::domain::RuntimeKind;
use gglib_core::ports::{LoadCause, LoadFailure, ModelLaunchSpec, ModelRuntimeError};
use tracing::warn;

/// Fails with the first thing `spec`'s launch would lack: its weights, then
/// its projector; and for an image model, `sd-server` itself
/// ([`ModelRuntimeError::ImageRuntimeNotInstalled`]), a file for every role
/// its family needs ([`ModelRuntimeError::ImageModelIncomplete`], naming them
/// all), and each linked file on disk, in role order.
pub(in crate::process::residency) async fn preflight(
    spec: &ModelLaunchSpec,
    sd_server: &Path,
) -> Result<(), ModelRuntimeError> {
    ensure_present(spec).await?;
    if spec.runtime() != RuntimeKind::StableDiffusion {
        return Ok(());
    }
    if !sd_server.is_file() {
        return Err(ModelRuntimeError::ImageRuntimeNotInstalled);
    }
    let missing = spec.missing_components();
    if !missing.is_empty() {
        return Err(ModelRuntimeError::ImageModelIncomplete {
            model: spec.name.clone(),
            missing,
        });
    }
    let mut components: Vec<_> = spec.components.iter().collect();
    components.sort_by_key(|c| c.role);
    for component in components {
        if !tokio::fs::try_exists(&component.path)
            .await
            .unwrap_or(false)
        {
            return Err(file_gone(spec, &component.path));
        }
    }
    Ok(())
}

/// Refuses `spec`'s launch when the engine that serves it, `binary`, is
/// known not to work: the engine check found it so and still does
/// ([`crate::engine::refuse_if_known_not_working`]). The refusal is the
/// check's sentence, the one the engine's status gives.
pub(in crate::process::residency) async fn engine_works(
    spec: &ModelLaunchSpec,
    binary: &Path,
) -> Result<(), ModelRuntimeError> {
    let runtime = spec.runtime();
    let path = binary.to_path_buf();
    let checked = tokio::task::spawn_blocking(move || {
        crate::engine::refuse_if_known_not_working(runtime, &path)
    })
    .await
    .map_err(|e| ModelRuntimeError::Internal(format!("the engine check failed: {e}")))?;
    checked.map_err(|not_working| {
        ModelRuntimeError::LoadFailed(Box::new(LoadFailure {
            model: spec.name.clone(),
            runtime,
            cause: LoadCause::EngineNotWorking {
                failure: not_working.failure.clone(),
                reason: not_working.to_string(),
            },
            fitted_context: None,
        }))
    })
}

/// The refusal of `spec`'s launch for `file`, which is not on disk. The path
/// is logged here, on the machine that has it, because another machine that
/// asked is told only which model ([`ModelRuntimeError::file_missing_remote_sentence`]).
fn file_gone(spec: &ModelLaunchSpec, file: &Path) -> ModelRuntimeError {
    let path = file.display().to_string();
    warn!(model = %spec.name, file = %path, "a model's file is missing; its launch is refused");
    ModelRuntimeError::ModelFileNotFound {
        model: spec.name.clone(),
        path,
    }
}

/// Fails with the first of `spec`'s files that is not on disk: the weights,
/// then the projector.
///
/// A missing projector is refused here by name, as missing weights are,
/// because llama-server given a `--mmproj` path with no file exits during
/// startup and the launch would report only that its server never became
/// healthy.
pub(super) async fn ensure_present(spec: &ModelLaunchSpec) -> Result<(), ModelRuntimeError> {
    for file in std::iter::once(&spec.file_path).chain(&spec.projector) {
        if !tokio::fs::try_exists(file).await.unwrap_or(false) {
            return Err(file_gone(spec, file));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "launch_files_tests.rs"]
mod tests;
