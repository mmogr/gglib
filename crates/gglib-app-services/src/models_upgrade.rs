//! Bringing a model's files to what its repository holds now: the update
//! check, and the download that follows it.
//!
//! One check for `gglib model check-updates`, `gglib model upgrade` and the
//! daemon's routes ([`ModelOps::check_update`]), and one update for all of
//! them, queued on the download manager ([`ModelOps::queue_upgrade`]). The
//! update does not ask the check first: it compares every file itself, the
//! ones on disk included, so it puts a damaged or a missing file right too.

use gglib_core::download::DownloadError;
use gglib_core::ports::{HfPortError, RepositoryError};
use gglib_core::services::{UpdateCheck, UpdateCheckError};

use crate::error::GuiError;
use crate::models::ModelOps;
use crate::types::UpgradeQueued;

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
    /// Model `id`'s update check: its files' records compared with what its
    /// repository holds now, asked of the Hub once. The one answer `gglib
    /// model check-updates`, `gglib model upgrade` and the daemon's `GET
    /// /api/models/{id}/updates` read. It reads no file on disk.
    ///
    /// # Errors
    ///
    /// Not found for a model that is not there, and for one whose repository
    /// or variant the Hub does not have; a conflict for one that did not come
    /// from the Hub; [`GuiError::TokenRequired`] for a repository the Hub does
    /// not show without a token; [`GuiError::HubLimited`] at the Hub's rate limit; otherwise internal.
    pub async fn check_update(&self, id: i64) -> Result<UpdateCheck, GuiError> {
        self.deps
            .core
            .verification()
            .check_for_updates(id)
            .await
            .map_err(|e| check_refused(id, e))
    }

    /// Queue the download that brings model `id`'s files to what its
    /// repository holds now
    /// ([`DownloadManagerPort::queue_upgrade`](gglib_core::ports::DownloadManagerPort::queue_upgrade)),
    /// and answer its ID once it is queued and started. Its row is in the
    /// queue snapshot, and cancelling it stops it.
    ///
    /// Every file on disk is checked, so a model with nothing new on the Hub
    /// and every file whole is queued too, and fetches nothing. Nothing is
    /// replaced until every file is in and verified. Once the model's row is
    /// written, the manager announces it as `model_updated`.
    ///
    /// A model that is being served is refused before the Hub is asked
    /// anything ([`refuse_if_served`](Self::refuse_if_served), the rule
    /// [`remove`](Self::remove) refuses by).
    ///
    /// # Errors
    ///
    /// A conflict for a model being served, for one that did not come from
    /// the Hub, and for one whose download is waiting or running already;
    /// and every other error the queue answers, by its class.
    pub async fn queue_upgrade(&self, id: i64) -> Result<UpgradeQueued, GuiError> {
        let model = crate::helpers::resolve_model(self.deps.core.models(), id).await?;
        self.refuse_if_served(&model).await?;
        if model.hf_repo_id.is_none() {
            let refused = UpdateCheckError::NotFromHub { name: model.name };
            return Err(check_refused(id, refused));
        }
        let queued = self.deps.core.downloads().queue_upgrade(id).await;
        let download = queued.map_err(|e| match e {
            DownloadError::AlreadyQueued { id } => GuiError::Conflict(format!(
                "A download of {id} is already waiting or running. Upgrade the model once it \
                 has ended."
            )),
            e => GuiError::from(e).context("The upgrade could not be queued"),
        })?;
        Ok(UpgradeQueued {
            id: download.to_string(),
        })
    }
}

#[cfg(test)]
#[path = "models_upgrade_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "models_upgrade_queue_tests.rs"]
mod queue_tests;
