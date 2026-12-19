//! Which model being served uses a file, as a download asks before it
//! replaces one.
//!
//! The daemon's runtime says which models are being served; each one's
//! files on disk are the ones
//! [`files_on_disk`](gglib_core::services::files_on_disk) gives, from its
//! row and its records.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use gglib_core::ports::{
    ModelFilesRepositoryPort, ModelRepository, ModelRuntimePort, ServedFilesPort, ServedModel,
};
use gglib_core::services::uses_file;

/// The models the daemon serves, and the files each uses.
pub(crate) struct ServedFiles {
    /// What is being served.
    pub(crate) runtime: Arc<dyn ModelRuntimePort>,
    /// Each served model's row.
    pub(crate) models: Arc<dyn ModelRepository>,
    /// Each served model's file records.
    pub(crate) model_files: Arc<dyn ModelFilesRepositoryPort>,
}

#[async_trait]
impl ServedFilesPort for ServedFiles {
    /// The first model being served that uses `path`. A model whose row or
    /// records cannot be read is passed over, as one that uses nothing.
    async fn served_model_using(&self, path: &Path) -> Option<ServedModel> {
        for handle in self.runtime.list_running().await {
            let Ok(model) = self.models.get_by_id(handle.model_id).await else {
                continue;
            };
            let records = self
                .model_files
                .get_by_model_id(model.id)
                .await
                .unwrap_or_default();
            let wanted = path.to_path_buf();
            let used = tokio::task::spawn_blocking(move || uses_file(&model, &records, &wanted))
                .await
                .unwrap_or(false);
            if used {
                return Some(ServedModel {
                    name: handle.model_name,
                    port: handle.port,
                });
            }
        }
        None
    }
}

#[cfg(test)]
#[path = "served_files_tests.rs"]
mod tests;
