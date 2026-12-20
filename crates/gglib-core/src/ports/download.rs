//! Download port definitions (trait abstractions).
//!
//! This module contains trait definitions for download-related operations
//! that abstract away infrastructure concerns.

use std::path::PathBuf;

use async_trait::async_trait;

use crate::domain::ComponentRole;
use crate::download::{DownloadError, GgufFileRole};
use crate::ports::huggingface::HfQuantInfo;

// ============================================================================
// Resolution Types
// ============================================================================

/// Result of resolving the files of one variant: the download group, as the
/// repositories held it when they were asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// The label of the variant resolved, as the repository's listing has it.
    pub label: String,
    /// The files to download. The weights come first, in shard order, then
    /// the projector fetched with them, when there is one, and last an image
    /// model's companions, each from its own repository.
    pub files: Vec<ResolvedFile>,
    /// Whether the weights are sharded (multi-part). A projector or a
    /// companion is not a shard.
    pub is_sharded: bool,
    /// The tags of the download's own repository, from the same answer as
    /// its files.
    pub tags: Vec<String>,
}

impl Resolution {
    /// The size of every file together, the projector's and the
    /// companions' included.
    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// Get the number of files, the projector and companions included.
    pub const fn file_count(&self) -> usize {
        self.files.len()
    }

    /// The weights files, in shard order.
    pub fn weights(&self) -> impl Iterator<Item = &ResolvedFile> {
        self.files.iter().filter(|f| f.is_weights())
    }

    /// An image model's companions: the files its family draws with beside
    /// its weights, each fetched from its own repository.
    pub fn components(&self) -> impl Iterator<Item = &ResolvedFile> {
        self.files.iter().filter(|f| f.component.is_some())
    }

    /// The number of weights shards (1 for a single-file model).
    pub fn shard_count(&self) -> usize {
        self.weights().count()
    }

    /// The projector fetched with the weights, when the repository has one.
    pub fn projector(&self) -> Option<&ResolvedFile> {
        self.files.iter().find(|f| f.role.is_projector())
    }

    /// The commit of the download's own repository the files were resolved
    /// at: its first file's, which is a weights file. Empty for a resolution
    /// of no files.
    pub fn commit(&self) -> &str {
        self.files.first().map_or("", |file| file.commit.as_str())
    }
}

/// A single resolved file: where it is on the Hub, at which commit, and the
/// bytes it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFile {
    /// Path within its repository.
    pub path: String,
    /// What the file is: weights, or the projector fetched with them. A
    /// companion keeps the default and is told apart by `component`.
    pub role: GgufFileRole,
    /// The role the file plays for an image model, when it is one of its
    /// companions. A companion is neither weights nor a projector.
    pub component: Option<ComponentRole>,
    /// Its size in bytes, as the Hub lists it.
    pub size: u64,
    /// Its SHA-256, as the Hub lists it: 64 lowercase hex characters.
    pub sha256: String,
    /// The repository it is fetched from: the download's own, or an image
    /// model's companion's.
    pub repo: String,
    /// The commit of `repo` it is fetched at.
    pub commit: String,
    /// The folder it goes in, when the model it is for has its files in one:
    /// with `None`, its repository's under the models directory.
    pub folder: Option<PathBuf>,
    /// What the model's record says the file on disk is, for one that is
    /// kept while it still is that, whatever the Hub lists now.
    pub recorded: Option<RecordedBytes>,
}

/// The bytes a record says a file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedBytes {
    /// Their size.
    pub size: u64,
    /// Their SHA-256: 64 lowercase hex characters.
    pub sha256: String,
}

impl ResolvedFile {
    /// Whether this is one of the model's weights files: neither its
    /// projector, a sidecar, nor a companion.
    pub const fn is_weights(&self) -> bool {
        self.role.is_weights() && self.component.is_none()
    }
}

/// Files resolved without a Hub, for tests: each in [`STAND_IN_REPO`] at its
/// commit, with a SHA-256 of its path.
#[cfg(any(test, feature = "test-utils"))]
impl ResolvedFile {
    /// A weights file at `path` of `size` bytes.
    #[must_use]
    pub fn stand_in(path: impl Into<String>, size: u64) -> Self {
        let path = path.into();
        Self {
            sha256: crate::ports::huggingface::fake_hub::stand_in_sha256(&path),
            path,
            role: GgufFileRole::Weights,
            component: None,
            size,
            repo: STAND_IN_REPO.to_owned(),
            commit: crate::ports::huggingface::fake_hub::commit_of(STAND_IN_REPO),
            folder: None,
            recorded: None,
        }
    }

    /// A projector at `path` of `size` bytes.
    #[must_use]
    pub fn stand_in_projector(path: impl Into<String>, size: u64) -> Self {
        Self {
            role: GgufFileRole::Projector,
            ..Self::stand_in(path, size)
        }
    }

    /// An image model's companion in `component`, at `path` of `size` bytes
    /// in `repo`, at that repository's commit.
    #[must_use]
    pub fn stand_in_companion(
        component: ComponentRole,
        repo: &str,
        path: impl Into<String>,
        size: u64,
    ) -> Self {
        Self {
            component: Some(component),
            repo: repo.to_owned(),
            commit: crate::ports::huggingface::fake_hub::commit_of(repo),
            ..Self::stand_in(path, size)
        }
    }

    /// This file in `repo`, at that repository's commit.
    #[must_use]
    pub fn in_repo(self, repo: &str) -> Self {
        Self {
            repo: repo.to_owned(),
            commit: crate::ports::huggingface::fake_hub::commit_of(repo),
            ..self
        }
    }
}

/// The repository a stand-in file is in.
#[cfg(any(test, feature = "test-utils"))]
pub const STAND_IN_REPO: &str = "owner/stand-in-GGUF";

/// A repository's variants as one answer listed them, and the commit that
/// answer was at, which their heads are read at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// The commit the repository was at.
    pub commit: String,
    /// Its variants, as the listing gives them, no role read.
    pub variants: Vec<HfQuantInfo>,
}

// ============================================================================
// Resolver Trait
// ============================================================================

/// Trait for resolving quantization-specific files from a model repository.
///
/// Implementations handle the specifics of querying APIs (`HuggingFace`, etc.)
/// to find GGUF files matching a requested quantization.
///
/// # Usage
///
/// ```ignore
/// let resolver: Arc<dyn QuantizationResolver> = /* ... */;
/// let resolution = resolver.resolve("unsloth/Llama-3-GGUF", "Q4_K_M").await?;
/// println!("Found {} files", resolution.file_count());
/// ```
#[async_trait]
pub trait QuantizationResolver: Send + Sync {
    /// Resolve the files of the variant `label` names, as a download group.
    async fn resolve(&self, repo_id: &str, label: &str) -> Result<Resolution, DownloadError>;

    /// The repository's variants, as its listing gives them, no role read,
    /// and the commit it was at.
    async fn list_available(&self, repo_id: &str) -> Result<Listing, DownloadError>;

    /// What `variant` of `repo_id` at `revision` is, from its first file's
    /// header; one that cannot be read is a model's.
    ///
    /// # Errors
    ///
    /// [`DownloadError::HubLimited`] when the Hub's rate limit refused the
    /// read: what the variant is was not read.
    async fn role_of(
        &self,
        repo_id: &str,
        revision: &str,
        variant: &HfQuantInfo,
    ) -> Result<GgufFileRole, DownloadError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolution(files: Vec<ResolvedFile>) -> Resolution {
        Resolution {
            label: "Q8_0".to_owned(),
            files,
            is_sharded: false,
            tags: Vec::new(),
        }
    }

    #[test]
    fn test_resolution_methods() {
        let resolution = resolution(vec![
            ResolvedFile::stand_in("model-00001-of-00002.gguf", 1000),
            ResolvedFile::stand_in("model-00002-of-00002.gguf", 500),
        ]);

        assert_eq!(resolution.file_count(), 2);
        assert_eq!(resolution.total_size(), 1500);
    }

    /// The commit a resolution names is its own repository's, which its
    /// first file is in, though a companion's is another.
    #[test]
    fn a_resolution_is_at_its_first_files_commit() {
        let resolution = resolution(vec![
            ResolvedFile::stand_in("flux1-schnell-q8_0.gguf", 1000),
            ResolvedFile::stand_in_companion(
                ComponentRole::Vae,
                "unsloth/FLUX.1-schnell",
                "ae.safetensors",
                300,
            ),
        ]);

        assert_eq!(resolution.commit(), resolution.files[0].commit);
        assert_ne!(resolution.commit(), resolution.files[1].commit);
    }

    /// Shards are counted among the weights; sizes and the file count cover
    /// the projector too.
    #[test]
    fn a_projector_is_a_file_of_the_group_and_not_a_shard() {
        let resolution = resolution(vec![
            ResolvedFile::stand_in("model-Q8_0.gguf", 1000),
            ResolvedFile::stand_in_projector("mmproj-F16.gguf", 300),
        ]);

        assert_eq!(resolution.shard_count(), 1);
        assert_eq!(resolution.file_count(), 2);
        assert_eq!(resolution.total_size(), 1300);
        assert_eq!(
            resolution
                .weights()
                .map(|f| f.path.as_str())
                .collect::<Vec<_>>(),
            ["model-Q8_0.gguf"]
        );
        assert_eq!(
            resolution.projector().map(|f| f.path.as_str()),
            Some("mmproj-F16.gguf")
        );
    }

    /// A companion is a file of the group, in its size and its count, and
    /// neither a shard of the weights nor the projector.
    #[test]
    fn a_companion_is_a_file_of_the_group_and_not_a_shard() {
        let resolution = resolution(vec![
            ResolvedFile::stand_in("flux1-schnell-q8_0.gguf", 1000),
            ResolvedFile::stand_in_companion(
                ComponentRole::Vae,
                "unsloth/FLUX.1-schnell",
                "ae.safetensors",
                300,
            ),
        ]);

        assert_eq!(resolution.shard_count(), 1);
        assert_eq!(resolution.file_count(), 2);
        assert_eq!(resolution.total_size(), 1300);
        assert_eq!(resolution.projector(), None);
        let companions: Vec<_> = resolution.components().collect();
        assert_eq!(companions.len(), 1);
        assert_eq!(companions[0].component, Some(ComponentRole::Vae));
        assert_eq!(companions[0].repo, "unsloth/FLUX.1-schnell");
        assert!(!companions[0].is_weights());
    }

    #[test]
    fn a_group_without_a_projector_has_none() {
        let resolution = resolution(vec![ResolvedFile::stand_in("model-Q8_0.gguf", 1000)]);

        assert_eq!(resolution.projector(), None);
        assert_eq!(resolution.shard_count(), 1);
    }
}
