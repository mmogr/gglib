//! Model files repository trait definition.
//!
//! This port defines the interface for reading the records of each file of
//! a model: its path, its role, and the size and SHA-256 the Hub listed for
//! it. They are written with the model's row, by
//! [`ModelRepository::store`](super::ModelRepository::store).

use async_trait::async_trait;

use super::RepositoryError;
use crate::domain::ModelFile;

/// The records of the files of each model, to read.
#[async_trait]
pub trait ModelFilesRepositoryPort: Send + Sync {
    /// Get the files of model `model_id`, in file order.
    async fn get_by_model_id(&self, model_id: i64) -> Result<Vec<ModelFile>, RepositoryError>;
}
