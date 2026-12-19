//! What a repository holds at one commit, as the Hub answers it in one
//! request: the commit, the repository's summary and every file in every
//! folder, each with its size and SHA-256.

use super::error::{HfPortError, HfPortResult};
use super::types::{HfFileInfo, HfQuantInfo, HfRepoInfo};
use super::variant_match::match_variant;
use super::variants::variants_of;

/// The sentence a file chosen for a download is refused with when the Hub
/// gives no SHA-256 for it: its bytes could not be checked.
#[must_use]
pub fn no_sha256_refusal(path: &str, repo: &str) -> String {
    format!(
        "{path} in {repo} has no SHA-256 on Hugging Face, so its bytes could not be checked. \
         It is not downloaded."
    )
}

/// One repository at one commit. Its methods answer what the repository's
/// files are without asking the Hub again.
#[derive(Debug, Clone)]
pub struct RepoSnapshot {
    /// The commit the files are at.
    pub commit: String,
    /// The repository's summary: its id, tags, chat template and counts.
    pub info: HfRepoInfo,
    /// Every file of the repository, in every folder, as the Hub lists them.
    pub files: Vec<HfFileInfo>,
}

impl RepoSnapshot {
    /// The repository's id (`owner/name`).
    #[must_use]
    pub fn model_id(&self) -> &str {
        &self.info.model_id
    }

    /// The repository's variants: its `.gguf` files grouped into shard sets
    /// and labelled by [`variants_of`]. No header is read, so each role is
    /// `None`.
    #[must_use]
    pub fn variants(&self) -> Vec<HfQuantInfo> {
        variants_of(
            self.files
                .iter()
                .map(|file| (file.path.as_str(), file.size)),
        )
    }

    /// The files, in shard order, of the variant `label` names as
    /// [`match_variant`] reads a request: by label, token or file name. For
    /// text a person typed; a model's stored label is looked up with
    /// [`Self::stored_variant_files`].
    ///
    /// # Errors
    ///
    /// [`HfPortError::QuantizationNotFound`] naming this repository when
    /// `label` names no single variant.
    pub fn variant_files(&self, label: &str) -> HfPortResult<Vec<HfFileInfo>> {
        let variants = self.variants();
        let variant = match_variant(&variants, label).map_err(|_| self.no_variant(label))?;
        Ok(self.files_of(variant))
    }

    /// The files, in shard order, of the variant whose label is `label`,
    /// ASCII case ignored (a repository's labels are unique so): how a
    /// model's stored label, which is always a label the repository gave,
    /// is found again. No token or file name is read, so a label the
    /// repository does not have never names another variant.
    ///
    /// # Errors
    ///
    /// [`HfPortError::QuantizationNotFound`] naming this repository when no
    /// variant has `label`.
    pub fn stored_variant_files(&self, label: &str) -> HfPortResult<Vec<HfFileInfo>> {
        let variants = self.variants();
        let variant = variants
            .iter()
            .find(|variant| variant.label.eq_ignore_ascii_case(label))
            .ok_or_else(|| self.no_variant(label))?;
        Ok(self.files_of(variant))
    }

    /// The not-found for `label` in this repository.
    fn no_variant(&self, label: &str) -> HfPortError {
        HfPortError::QuantizationNotFound {
            model_id: self.model_id().to_owned(),
            quantization: label.to_owned(),
        }
    }

    /// The files of `variant` this snapshot holds, in shard order.
    fn files_of(&self, variant: &HfQuantInfo) -> Vec<HfFileInfo> {
        variant
            .file_paths
            .iter()
            .filter_map(|path| self.file(path).cloned())
            .collect()
    }

    /// The file at `path`, or `None` when the repository holds none there.
    #[must_use]
    pub fn file(&self, path: &str) -> Option<&HfFileInfo> {
        self.files.iter().find(|file| file.path == path)
    }
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
