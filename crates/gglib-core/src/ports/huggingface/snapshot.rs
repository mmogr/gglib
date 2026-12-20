//! What a repository holds at one commit, as the Hub answers it in one
//! request: the commit, the repository's summary and every file in every
//! folder, each with its size and SHA-256.

use super::error::{HfPortError, HfPortResult};
use super::types::{HfFileInfo, HfQuantInfo, HfRepoInfo};
#[cfg(any(test, feature = "test-utils"))]
use super::variant_match::match_variant;
use super::variants::{key_and_stem, variants_of};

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

    /// The variant a model's weights file is of, found by its path alone:
    /// the variant that holds `weights`, the path of the model's first
    /// weights record, or else the one variant with that path less the shard
    /// numbering, as when the same weights are split into other parts.
    ///
    /// `None` when neither finds one, and when two variants share the path
    /// less its numbering: no other variant ever stands in for a model's.
    #[must_use]
    pub fn variant_of_weights(&self, weights: &str) -> Option<HfQuantInfo> {
        let mut variants = self.variants();
        let holds = |variant: &HfQuantInfo| variant.file_paths.iter().any(|path| path == weights);
        if let Some(at) = variants.iter().position(holds) {
            return Some(variants.swap_remove(at));
        }
        let (_, stem) = key_and_stem(weights)?;
        let of_stem = |variant: &HfQuantInfo| {
            let first = variant.file_paths.first();
            first
                .and_then(|path| key_and_stem(path))
                .is_some_and(|(_, other)| other == stem)
        };
        let mut found = variants.into_iter().filter(of_stem);
        match (found.next(), found.next()) {
            (Some(one), None) => Some(one),
            _ => None,
        }
    }

    /// The variant a model in the library is of: the one its weights are of
    /// ([`Self::variant_of_weights`]), `weights` being the path of its first
    /// weights record, or else the one whose label is exactly `label`, the
    /// model's stored label, ASCII case ignored.
    ///
    /// A stored label is one the repository gave, so it is compared whole: no
    /// token or file name is read from it, as
    /// [`match_variant`](super::match_variant) reads a request.
    ///
    /// # Errors
    ///
    /// [`HfPortError::QuantizationNotFound`] naming this repository when
    /// neither finds one.
    pub fn stored_variant(&self, weights: Option<&str>, label: &str) -> HfPortResult<HfQuantInfo> {
        weights
            .and_then(|weights| self.variant_of_weights(weights))
            .or_else(|| {
                self.variants()
                    .into_iter()
                    .find(|variant| variant.label.eq_ignore_ascii_case(label))
            })
            .ok_or_else(|| self.no_variant(label))
    }

    /// The not-found for `label` in this repository.
    fn no_variant(&self, label: &str) -> HfPortError {
        HfPortError::QuantizationNotFound {
            model_id: self.model_id().to_owned(),
            quantization: label.to_owned(),
        }
    }

    /// The files of `variant` this snapshot holds, in shard order.
    #[must_use]
    pub fn files_of(&self, variant: &HfQuantInfo) -> Vec<HfFileInfo> {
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

/// For a test that asks for files as a person would.
#[cfg(any(test, feature = "test-utils"))]
impl RepoSnapshot {
    /// The files, in shard order, of the variant `label` names as
    /// [`match_variant`] reads a request: by label, token or file name. For
    /// text a person typed; the variant of a model in the library is
    /// [`Self::stored_variant`].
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
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
