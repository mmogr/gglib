//! One file of a repository, named by its path: its first bytes.

use url::Url;

use crate::error::HfResult;
use crate::http::HttpBackend;
use crate::models::HfRepoRef;
use crate::url::file_address;

use super::HfClient;

impl<B: HttpBackend> HfClient<B> {
    /// The first `max_bytes` bytes of the file at `path` at `revision`,
    /// read from the address a download reads the whole file from
    /// ([`file_address`]).
    pub(crate) async fn read_head(
        &self,
        repo: &HfRepoRef,
        path: &str,
        revision: &str,
        max_bytes: u64,
    ) -> HfResult<Vec<u8>> {
        let url = Url::parse(&file_address(&self.config, &repo.id(), path, revision))?;
        self.backend.get_head(&url, max_bytes).await
    }

    /// At most `max_bytes` bytes of the file at `path` at `revision` from
    /// byte `start`: a head read further without reading its first bytes
    /// again.
    pub(crate) async fn read_range(
        &self,
        repo: &HfRepoRef,
        path: &str,
        revision: &str,
        start: u64,
        max_bytes: u64,
    ) -> HfResult<Vec<u8>> {
        let url = Url::parse(&file_address(&self.config, &repo.id(), path, revision))?;
        self.backend.get_range(&url, start, max_bytes).await
    }
}

#[cfg(test)]
#[path = "one_file_tests.rs"]
mod tests;
