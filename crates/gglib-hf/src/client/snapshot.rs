//! What a repository holds, asked of the Hub in one request.

use gglib_core::ports::huggingface::RepoSnapshot;

use crate::error::HfResult;
use crate::http::HttpBackend;
use crate::models::HfRepoRef;
use crate::parsing::snapshot_from_json;
use crate::url::build_snapshot_url;

use super::HfClient;

impl<B: HttpBackend> HfClient<B> {
    /// The repository's snapshot: its model info asked with `blobs=true`,
    /// read by [`snapshot_from_json`].
    pub(crate) async fn snapshot(&self, repo: &HfRepoRef) -> HfResult<RepoSnapshot> {
        let url = build_snapshot_url(&self.config, repo);
        let json: serde_json::Value = self.backend.get_json(&url).await?;
        snapshot_from_json(&json, &repo.id())
    }
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
