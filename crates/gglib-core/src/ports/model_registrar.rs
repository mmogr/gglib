//! Model registrar port definition.
//!
//! This port defines the interface for registering downloaded models
//! in the database. It breaks the circular dependency between download
//! and core services by allowing the download crate to depend on a trait
//! rather than concrete `AppCore`.

use async_trait::async_trait;
use std::path::Path;

use super::RepositoryError;
use super::download::ResolvedFile;
use crate::domain::{ComponentRole, LibraryModel, Model};

/// Information about a completed download for model registration.
///
/// This is a pure data transfer object containing all information
/// needed to register a model after download completes.
#[derive(Debug, Clone)]
pub struct CompletedDownload {
    /// Path to the primary downloaded file: the weights, or their first
    /// shard. Never the projector.
    pub primary_path: std::path::PathBuf,
    /// All downloaded file paths: the weights, then the projector, then an
    /// image model's companions.
    pub all_paths: Vec<std::path::PathBuf>,
    /// The projector downloaded with the weights, when the group had one.
    pub projector_path: Option<std::path::PathBuf>,
    /// An image model's companions downloaded with its weights, each with the
    /// role it plays, in the group's order. Empty for any other model.
    pub components: Vec<(ComponentRole, std::path::PathBuf)>,
    /// The label of the Hub variant downloaded, as the repository's listing
    /// gives it; `None` when the download named none.
    pub variant_label: Option<String>,
    /// Repository ID (e.g., "unsloth/Llama-3-GGUF").
    pub repo_id: String,
    /// Commit SHA at time of download.
    pub commit_sha: String,
    /// Whether the weights were downloaded as several shards.
    pub is_sharded: bool,
    /// Ordered list of the weights shards for sharded models (None for single-file models).
    pub file_paths: Option<Vec<std::path::PathBuf>>,
    /// `HuggingFace` tags for the model.
    pub hf_tags: Vec<String>,
    /// Each file as it was resolved, with its size and SHA-256 (for the
    /// `model_files` table),
    /// one per file of the group, the projector and companions included.
    pub hf_file_entries: Vec<ResolvedFile>,
}

/// A download registered in the library.
#[derive(Debug, Clone)]
pub struct RegisteredDownload {
    /// The model as stored.
    pub model: Model,
    /// Why the model was stored without the details its file's header holds:
    /// the GGUF reader's own words for refusing the file. `None` when the
    /// reader accepted it.
    pub metadata_refusal: Option<String>,
    /// Why the group's projector was not linked to the model: its header
    /// refused it, or the model keeps a link to another file. `None` when it
    /// is the model's projector, and when the group had no projector.
    pub projector_refusal: Option<String>,
    /// A sentence for each of the group's companions not linked to the
    /// model: its tensors refused it for its role, or the model keeps a link
    /// to another file. Empty when every one is linked, and for a group that
    /// brought none.
    pub component_refusals: Vec<String>,
}

impl CompletedDownload {
    /// Get the primary file path for database registration.
    ///
    /// For sharded models, this returns the first shard path
    /// (required by llama-server for loading split models).
    pub fn db_path(&self) -> &Path {
        &self.primary_path
    }
}

/// Port for registering downloaded models in the library.
///
/// This trait is implemented by core services and injected into the download
/// manager, which reads what the library holds through it and registers what
/// it downloads, without coupling to `AppCore`.
#[async_trait]
pub trait ModelRegistrarPort: Send + Sync {
    /// Every model in the library, with the records of its files.
    ///
    /// # Errors
    ///
    /// When the rows or the records cannot be read.
    async fn library(&self) -> Result<Vec<LibraryModel>, RepositoryError>;

    /// Register a finished download: as a new model, or, with `into`, in the
    /// row of the model it was downloaded for.
    ///
    /// The details come from the header of the primary file, which for a
    /// sharded model is its first shard. A file the reader refuses is
    /// registered all the same, without them, and the answer carries the
    /// reader's words.
    ///
    /// The projector and an image model's companions are linked when each
    /// passes the check a hand-made link passes, and the answer says why one
    /// was not. A link the model holds is kept. The one that gives way is a
    /// projector an earlier download brought, when the repository has it no
    /// more and this download brought its successor.
    ///
    /// The row, its links, the records of its files, and other models'
    /// records of the same files are written together, or none of them is. A
    /// model's id, name, tags and settings are its owner's and stay.
    ///
    /// # Errors
    ///
    /// [`RepositoryError::NotFound`] when the model `into` names is gone,
    /// [`RepositoryError::AlreadyExists`] when another model holds the same
    /// files, and a failure of the store.
    async fn register_model(
        &self,
        download: &CompletedDownload,
        into: Option<i64>,
    ) -> Result<RegisteredDownload, RepositoryError>;
}
