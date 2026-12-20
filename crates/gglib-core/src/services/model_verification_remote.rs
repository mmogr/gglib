//! The update check, asked of a model's repository: the one verification
//! operation that needs the Hub. The comparison is `model_update_check`'s.

use super::model_update_check::{UpdateCheck, UpdateCheckError, update_check};
use super::model_verification::ModelVerificationService;

impl ModelVerificationService {
    /// Model `model_id`'s update check ([`update_check`]): its records
    /// compared with what its repository holds now, asked of the Hub once.
    ///
    /// # Errors
    ///
    /// [`UpdateCheckError::NotFromHub`] for a model with no repository or no
    /// label, before the Hub is asked; [`UpdateCheckError::Repository`] when
    /// the model or its records cannot be read, a missing model as
    /// [`RepositoryError::NotFound`](crate::ports::RepositoryError::NotFound);
    /// and [`update_check`]'s errors and the
    /// Hub's own.
    pub async fn check_for_updates(&self, model_id: i64) -> Result<UpdateCheck, UpdateCheckError> {
        let model = self
            .model_repo
            .get_by_id(model_id)
            .await
            .map_err(UpdateCheckError::Repository)?;
        let (Some(repo_id), Some(label)) = (&model.hf_repo_id, &model.variant_label) else {
            return Err(UpdateCheckError::NotFromHub { name: model.name });
        };
        let records = self
            .files_of(model_id)
            .await
            .map_err(UpdateCheckError::Repository)?;
        let snapshot = self
            .hf_client
            .snapshot(repo_id)
            .await
            .map_err(UpdateCheckError::Hub)?;
        update_check(model_id, &records, &snapshot, label)
    }
}

#[cfg(test)]
#[path = "model_verification_remote_tests.rs"]
pub(super) mod tests;

#[cfg(test)]
#[path = "model_verification_store_tests.rs"]
mod store_tests;

#[cfg(test)]
#[path = "model_verification_folder_tests.rs"]
mod folder_tests;

#[cfg(test)]
#[path = "model_verification_health_tests.rs"]
mod health_tests;
