//! Upgrading a model to what its repository holds now: the update check,
//! and the download that follows it.
//!
//! One check for `gglib model check-updates`, `gglib model upgrade` and the
//! daemon's routes ([`ModelOps::check_update`]), and the upgrade gates on
//! it: a model the check finds up to date is not downloaded. The CLI
//! downloads in its own process; the daemon queues the download.

use std::sync::Arc;

use gglib_core::download::DownloadError;
use gglib_core::events::AppEvent;
use gglib_core::ports::{HfPortError, ModelRegistrarPort, RepositoryError};
use gglib_core::services::{UpdateCheck, UpdateCheckError};
use gglib_download::cli_exec::{CliDownloadResult, CliUpdateRequest, RowCallback};

use crate::error::GuiError;
use crate::models::ModelOps;
use crate::types::{UpgradeOutcome, UpgradeQueued};

/// What an upgrade of a model starts from, once it may go ahead: the model,
/// the repository and label it downloads again, and the update check.
struct Due {
    model: gglib_core::Model,
    repo: String,
    quant: String,
    check: UpdateCheck,
}

/// What an update check that could not be made is to a caller of model
/// `id`'s: a model that is not there is not found, and one with nothing to
/// compare a conflict in the check's sentence. What the Hub answered is its
/// class's error ([`HfPortError::class`]), a variant the repository does not
/// have in the check's sentence. Any other failure is internal.
fn check_refused(id: i64, error: UpdateCheckError) -> GuiError {
    match error {
        UpdateCheckError::Repository(RepositoryError::NotFound(_)) => GuiError::NotFound {
            entity: "model",
            id: id.to_string(),
        },
        refused @ UpdateCheckError::NotFromHub { .. } => GuiError::Conflict(refused.to_string()),
        // In the check's words, which say what the model has to do with it.
        UpdateCheckError::Hub(HfPortError::QuantizationNotFound { .. }) => {
            GuiError::Missing(error.to_string())
        }
        UpdateCheckError::Hub(hub) => GuiError::from(hub).context("Could not check for updates"),
        other => GuiError::Internal(other.to_string()),
    }
}

impl ModelOps {
    /// The repository and label an upgrade downloads again: the ones the
    /// model was stored with. A model with either missing did not come from
    /// `HuggingFace`, and is refused.
    fn upgrade_source(model: &gglib_core::Model) -> Result<(String, String), GuiError> {
        match (&model.hf_repo_id, &model.variant_label) {
            (Some(repo), Some(label)) => Ok((repo.clone(), label.clone())),
            _ => Err(GuiError::ValidationFailed(
                "Model is not from HuggingFace, cannot update".into(),
            )),
        }
    }

    /// Model `id`'s update check: its files compared with what its
    /// repository holds now, asked of the Hub once with the core's own
    /// client, which meets the Hub's rate limit as the core was built to.
    /// The one answer `gglib model check-updates`, `gglib model upgrade`,
    /// the daemon's `GET /api/models/{id}/updates` and every upgrade read.
    ///
    /// # Errors
    ///
    /// Not found for a model that is not there, and for one whose repository
    /// or variant the Hub does not have; a conflict for one that did not come
    /// from the Hub; [`GuiError::TokenRequired`] for a gated repository;
    /// [`GuiError::HubLimited`] at the Hub's rate limit; otherwise internal.
    pub async fn check_update(&self, id: i64) -> Result<UpdateCheck, GuiError> {
        self.deps
            .core
            .verification()
            .check_for_updates(id)
            .await
            .map_err(|e| check_refused(id, e))
    }

    /// Model `id`, ready to upgrade: one being served is refused before the
    /// Hub is asked anything, then one with no repository or label, and
    /// then the update check is made.
    async fn upgrade_due(&self, id: i64) -> Result<Due, GuiError> {
        let model = crate::helpers::resolve_model(self.deps.core.models(), id).await?;
        self.refuse_if_served(&model).await?;
        let (repo, quant) = Self::upgrade_source(&model)?;
        let check = self.check_update(id).await?;
        Ok(Due {
            model,
            repo,
            quant,
            check,
        })
    }

    /// Download the model's files again where the update check found them
    /// changed, added or gone, in this process, and rewrite the row —
    /// `gglib model upgrade`.
    ///
    /// The row is rewritten by the registrar's upgrade step
    /// ([`ModelRegistrarPort::register_model`]):
    /// the model keeps its id and every field its owner set, a projector the
    /// download brought is linked when the model has none, and each file's
    /// `model_files` record takes its new OID.
    ///
    /// A model that is being served is refused before the Hub is asked
    /// anything ([`refuse_if_served`](Self::refuse_if_served), the rule
    /// [`remove`](Self::remove) refuses by): the forced download replaces
    /// the file its llama-server has open.
    ///
    /// Checks first ([`check_update`](Self::check_update)) and returns
    /// `updated: false` without downloading when the check finds the model
    /// up to date. The HF token is the one the core was built
    /// with, on every surface. The call does not return until the download
    /// finishes. Nothing serialises two upgrades of the same model this way:
    /// concurrent callers both download and the last one wins the row.
    ///
    /// The download is not on the queue, so no snapshot shows it. `rows` is
    /// handed its row while the files are fetched, for a caller that can
    /// draw it; with `None` its progress is shown nowhere. The daemon's
    /// route queues the download instead
    /// ([`queue_upgrade`](Self::queue_upgrade)).
    pub async fn apply_upgrade(
        &self,
        id: i64,
        rows: Option<RowCallback>,
    ) -> Result<UpgradeOutcome, GuiError> {
        let parser = Arc::clone(&self.deps.gguf_parser);
        let download =
            |request, rows| gglib_download::cli_exec::update_model(request, parser, rows);
        self.apply_upgrade_with(id, rows, download).await
    }

    /// [`apply_upgrade`](Self::apply_upgrade) with the download passed in:
    /// `download`, given the request and `rows`.
    async fn apply_upgrade_with<D, DF>(
        &self,
        id: i64,
        rows: Option<RowCallback>,
        download: D,
    ) -> Result<UpgradeOutcome, GuiError>
    where
        D: FnOnce(CliUpdateRequest, Option<RowCallback>) -> DF,
        DF: Future<Output = anyhow::Result<CliDownloadResult>> + Send + 'static,
    {
        let Due {
            model,
            repo,
            quant,
            check,
        } = self.upgrade_due(id).await?;
        if check.up_to_date {
            return Ok(UpgradeOutcome {
                updated: false,
                file_path: None,
            });
        }
        let models_dir = gglib_core::paths::resolve_models_dir(None)
            .map_err(|e| GuiError::Internal(format!("Could not resolve models dir: {e}")))?
            .path;

        // Detached deliberately. The forced re-download writes each new file
        // beside the old one and moves it into place once complete, so if
        // this ran inline in an Axum request future a client disconnect could
        // drop it after a move and before the row rewrite, leaving new bytes
        // under file records that hold the old SHA-256s. Spawning means the download
        // and the row rewrite always finish as a pair; only the reply is lost.
        let registrar = self.deps.core.registrar(Arc::clone(&self.deps.gguf_parser));
        let emitter = Arc::clone(&self.deps.emitter);
        let request = CliUpdateRequest {
            model_path: model.file_path.clone(),
            repo_id: repo,
            quantization: quant,
            models_dir,
            token: self.deps.core.hf_token(),
            on_limit: self.deps.core.on_hub_limit(),
            gate: self.deps.core.hub_gate(),
            connections: self.deps.core.download_connections(),
        };

        let download = download(request, rows);
        tokio::spawn(async move {
            let result = download
                .await
                .map_err(|e| GuiError::Internal(format!("Upgrade download failed: {e}")))?;

            let upgraded = registrar
                .register_model(&result.completed(), Some(id))
                .await
                .map_err(|e| GuiError::from(e).context("Failed to update model row"))?;
            let refusals = upgraded.projector_refusal.iter();
            for refusal in refusals.chain(&upgraded.component_refusals) {
                tracing::warn!(model_id = id, %refusal, "An upgraded model's file was not linked");
            }
            let model = upgraded.model;

            // The widest staleness window in the file: this lands minutes
            // after the request that started it, having rewritten `file_path`
            // and the file records, and by then a second client is likely open.
            emitter.emit(AppEvent::model_updated((&model).into()));

            Ok(UpgradeOutcome {
                updated: true,
                file_path: Some(result.primary_path.display().to_string()),
            })
        })
        .await
        .map_err(|e| GuiError::Internal(format!("Upgrade task panicked: {e}")))?
    }

    /// [`apply_upgrade`](Self::apply_upgrade) on the download queue, for the
    /// daemon's route: it answers once the download is queued and started,
    /// with its ID. The download's row is in the queue snapshot, and
    /// cancelling the download stops it. Once its last file is in, the
    /// manager rewrites the model's row with the registrar's upgrade step
    /// and announces it as `model_updated`.
    ///
    /// The refusals and the check are `apply_upgrade`'s, and a model the
    /// check finds up to date answers no ID: nothing is queued. The files
    /// are fetched at the commit the repository is at when the download
    /// resolves them.
    ///
    /// Each file on disk is kept until its new copy is in place, and is
    /// replaced then, one file at a time: an upgrade cancelled part-way
    /// leaves files of two revisions.
    pub async fn queue_upgrade(&self, id: i64) -> Result<UpgradeQueued, GuiError> {
        let Due {
            repo, quant, check, ..
        } = self.upgrade_due(id).await?;
        if check.up_to_date {
            return Ok(UpgradeQueued { id: None });
        }

        let queued = self.deps.core.downloads().queue_upgrade(repo, quant, id);
        let download = queued.await.map_err(|e| match e {
            DownloadError::AlreadyQueued { id } => GuiError::Conflict(format!(
                "A download of {id} is already waiting or running. Upgrade the model once it \
                 has ended."
            )),
            e => GuiError::from(e).context("The upgrade could not be queued"),
        })?;
        Ok(UpgradeQueued {
            id: Some(download.to_string()),
        })
    }
}

#[cfg(test)]
#[path = "models_upgrade_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "models_upgrade_links_tests.rs"]
mod links_tests;

#[cfg(test)]
#[path = "models_upgrade_queue_tests.rs"]
mod queue_tests;
