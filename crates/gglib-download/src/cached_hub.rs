//! The Hub as one download's choice reads it: each repository's snapshot
//! asked once, and each file's first bytes read once, a longer read
//! continuing where the last one ended.
//!
//! Choosing a variant reads the repository's snapshot, a head of each
//! variant walked, a whole header of one that fits, and the heads again to
//! find the repository's projector; resolving the choice reads the snapshot
//! again, and an image model's companions read their own repositories'.
//! [`CachedHub`] stands between those reads and the Hub for as long as one
//! download is chosen and resolved, so each repository is asked for once and
//! each byte of a head is fetched once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use gglib_core::ports::huggingface::{
    HfClientPort, HfPortResult, HfSearchOptions, HfSearchResult, RepoSnapshot,
};

/// What has been read of one file: its first bytes, and whether they are
/// all of it.
#[derive(Clone, Default)]
struct Read {
    bytes: Vec<u8>,
    whole: bool,
}

/// A Hub client that keeps what it has read. See the module docs.
pub(crate) struct CachedHub {
    inner: Arc<dyn HfClientPort>,
    snapshots: Mutex<HashMap<String, RepoSnapshot>>,
    /// What has been read of each file, by repository, path and revision.
    heads: Mutex<HashMap<(String, String, String), Read>>,
}

impl CachedHub {
    /// A cache in front of `inner`, holding nothing yet.
    pub(crate) fn new(inner: Arc<dyn HfClientPort>) -> Self {
        Self {
            inner,
            snapshots: Mutex::new(HashMap::new()),
            heads: Mutex::new(HashMap::new()),
        }
    }
}

#[async_trait]
impl HfClientPort for CachedHub {
    async fn search(&self, options: &HfSearchOptions) -> HfPortResult<HfSearchResult> {
        self.inner.search(options).await
    }

    /// The snapshot held for `model_id`, else the one `inner` answers,
    /// kept.
    async fn snapshot(&self, model_id: &str) -> HfPortResult<RepoSnapshot> {
        let held = self
            .snapshots
            .lock()
            .ok()
            .and_then(|held| held.get(model_id).cloned());
        if let Some(held) = held {
            return Ok(held);
        }
        let fetched = self.inner.snapshot(model_id).await?;
        if let Ok(mut held) = self.snapshots.lock() {
            held.insert(model_id.to_owned(), fetched.clone());
        }
        Ok(fetched)
    }

    /// The first `max_bytes` of the file at `revision`, from what is held
    /// when it covers them, else read on from where the last read of the
    /// file at that revision ended.
    async fn read_head(
        &self,
        model_id: &str,
        path: &str,
        revision: &str,
        max_bytes: u64,
    ) -> HfPortResult<Vec<u8>> {
        let key = (model_id.to_owned(), path.to_owned(), revision.to_owned());
        let mut read = self
            .heads
            .lock()
            .ok()
            .and_then(|heads| heads.get(&key).cloned())
            .unwrap_or_default();
        let want = usize::try_from(max_bytes).unwrap_or(usize::MAX);
        if !read.whole && read.bytes.len() < want {
            let start = read.bytes.len() as u64;
            let asked = max_bytes - start;
            let more = if start == 0 {
                self.inner
                    .read_head(model_id, path, revision, max_bytes)
                    .await?
            } else {
                self.inner
                    .read_range(model_id, path, revision, start, asked)
                    .await?
            };
            read.whole = (more.len() as u64) < asked;
            read.bytes.extend_from_slice(&more);
            if let Ok(mut heads) = self.heads.lock() {
                heads.insert(key, read.clone());
            }
        }
        read.bytes.truncate(want);
        Ok(read.bytes)
    }

    fn file_url(&self, model_id: &str, path: &str, revision: &str) -> String {
        self.inner.file_url(model_id, path, revision)
    }

    async fn fetch_generation_config(
        &self,
        model_id: &str,
        revision: &str,
    ) -> HfPortResult<Option<String>> {
        self.inner.fetch_generation_config(model_id, revision).await
    }
}

#[cfg(test)]
#[path = "cached_hub_tests.rs"]
mod tests;
