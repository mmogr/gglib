//! Model files repository trait definition.
//!
//! This port defines the interface for the records of each file of a model:
//! its path, its role, and the size and SHA-256 the Hub listed for it.
//! Implementations must handle all storage details internally.

use async_trait::async_trait;

use super::RepositoryError;
use crate::domain::{ModelFile, NewModelFile, SameFile};

/// Repository for the files of each model.
///
/// The registrar records a model's files as a download brings them.
/// Verification, the update check and repair read those records.
#[async_trait]
pub trait ModelFilesRepositoryPort: Send + Sync {
    /// Record `files` as model `model_id`'s, in place of the records it had,
    /// and give each of `same_file_elsewhere`, another model's record of a
    /// file among them, the size and SHA-256 it names: all at once, or
    /// nothing.
    async fn record(
        &self,
        model_id: i64,
        files: &[NewModelFile],
        same_file_elsewhere: &[SameFile],
    ) -> Result<(), RepositoryError>;

    /// Get the files of model `model_id`, in file order.
    async fn get_by_model_id(&self, model_id: i64) -> Result<Vec<ModelFile>, RepositoryError>;
}
