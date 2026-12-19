//! `HuggingFace` client port trait.

use super::error::HfPortResult;
use super::snapshot::RepoSnapshot;
use super::types::{HfSearchOptions, HfSearchResult};
use async_trait::async_trait;

/// How much of a weights file's head is read to learn what it is before it
/// is downloaded: 1 MiB.
///
/// An image model's GGUF header holds no metadata, only its tensor table:
/// the measured Flux.1 schnell `Q8_0` header ends at byte 53,912 and the
/// Qwen-Image 2.1 `Q8_0` header at 20,499. A chat model's metadata (its
/// tokenizer above all) runs past this, and its head is then simply not read
/// as an image model's.
pub const SNIFF_HEAD_BYTES: u64 = 1 << 20;

/// The root of the Hub's own site, under which it serves every file.
pub const HUB_ROOT: &str = "https://huggingface.co";

/// The address the Hub at `root` ([`HUB_ROOT`] for Hugging Face's own)
/// serves the bytes of the file at `path` in repository `model_id` from, at
/// `revision` (a branch, tag or commit).
///
/// The resolve endpoint: it answers with a redirect to the CDN for an LFS
/// object, and the CDN honours `Range` requests.
///
/// A `#` or `?` in a file's name is written escaped, so the address still
/// names the whole file where it would otherwise end at a fragment or a
/// query.
#[must_use]
pub fn hub_file_url(root: &str, model_id: &str, path: &str, revision: &str) -> String {
    let root = root.trim_end_matches('/');
    let path = path.replace('#', "%23").replace('?', "%3F");
    format!("{root}/{model_id}/resolve/{revision}/{path}")
}

/// Port trait for `HuggingFace` Hub operations.
///
/// This trait defines the interface that the core domain uses to interact
/// with `HuggingFace`. The implementation lives in `gglib-hf`.
///
/// # Design
///
/// - Uses core-owned DTOs, not `HuggingFace` API types
/// - Returns `HfPortError` for all failures
/// - Async methods for network operations
/// - No implementation details leak through this interface
#[async_trait]
pub trait HfClientPort: Send + Sync {
    /// Search for GGUF models on `HuggingFace`.
    async fn search(&self, options: &HfSearchOptions) -> HfPortResult<HfSearchResult>;

    /// What repository `model_id` holds now, in one request: its commit,
    /// its summary, and every file in every folder with its size and
    /// SHA-256.
    ///
    /// # Errors
    ///
    /// [`super::HfPortError::ModelNotFound`] for a repository the Hub does
    /// not have, [`super::HfPortError::AuthRequired`] for one it will not
    /// show without a token, the rate limit, and an answer that names no
    /// commit as [`super::HfPortError::InvalidResponse`].
    async fn snapshot(&self, model_id: &str) -> HfPortResult<RepoSnapshot>;

    /// Read the first bytes of the file at `path` in repository `model_id`
    /// at `revision` (a commit, or a branch or tag), at most `max_bytes` of
    /// them.
    ///
    /// A ranged read of the address a download reads the whole file from, so
    /// a header can be read before the file is fetched. A file shorter than
    /// `max_bytes` answers all of itself.
    async fn read_head(
        &self,
        model_id: &str,
        path: &str,
        revision: &str,
        max_bytes: u64,
    ) -> HfPortResult<Vec<u8>>;

    /// At most `max_bytes` bytes of the file at `path` in repository
    /// `model_id` at `revision` from byte `start`: a [`Self::read_head`]
    /// read further, without its first bytes asked for again.
    ///
    /// By default the head is read again to `start + max_bytes` and cut, for
    /// a client that cannot read from an offset.
    async fn read_range(
        &self,
        model_id: &str,
        path: &str,
        revision: &str,
        start: u64,
        max_bytes: u64,
    ) -> HfPortResult<Vec<u8>> {
        let head = self
            .read_head(model_id, path, revision, start.saturating_add(max_bytes))
            .await?;
        let from = usize::try_from(start).unwrap_or(usize::MAX).min(head.len());
        Ok(head[from..].to_vec())
    }

    /// The address a download reads the whole of the file at `path` in
    /// repository `model_id` from, at `revision`: by default Hugging Face's
    /// own, [`hub_file_url`] at [`HUB_ROOT`].
    fn file_url(&self, model_id: &str, path: &str, revision: &str) -> String {
        hub_file_url(HUB_ROOT, model_id, path, revision)
    }

    /// Fetch a repository's `generation_config.json` at `revision`, if it
    /// has one there.
    ///
    /// `Ok(None)` means the repo has no such file — the ordinary answer for a
    /// GGUF quant repo, and not a fault. `Err` means the fetch itself failed:
    /// gated repo, no network, rate limit.
    ///
    /// # Why this has a default implementation
    ///
    /// It returns `Ok(None)`, which is semantically exact for a client that
    /// cannot fetch one. The caller
    /// ([`crate::services::fetch_published_sampling`]) treats every negative answer the
    /// same way — carry on and fall back to the tag guess — so a client that
    /// does not implement this degrades to gglib's pre-existing behaviour
    /// rather than failing an import.
    async fn fetch_generation_config(
        &self,
        model_id: &str,
        revision: &str,
    ) -> HfPortResult<Option<String>> {
        let _ = (model_id, revision);
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    // Verify the trait is object-safe
    fn _assert_object_safe(_: Arc<dyn HfClientPort>) {}

    #[test]
    fn a_file_address_keeps_a_hash_and_a_question_mark_in_its_path() {
        let address = hub_file_url(HUB_ROOT, "o/r", "sub/model #1?.gguf", "main");

        let url = url::Url::parse(&address).unwrap();
        assert_eq!(url.path(), "/o/r/resolve/main/sub/model%20%231%3F.gguf");
        assert_eq!(url.query(), None);
        assert_eq!(url.fragment(), None);
    }

    #[test]
    fn a_file_address_is_under_the_root_at_the_revision() {
        assert_eq!(
            hub_file_url("http://127.0.0.1:9/", "o/r", "q/m.gguf", "abc123"),
            "http://127.0.0.1:9/o/r/resolve/abc123/q/m.gguf"
        );
    }
}
