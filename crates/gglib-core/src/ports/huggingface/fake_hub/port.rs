//! [`FakeHub`] answering the port from the repositories it holds.

use std::time::Duration;

use async_trait::async_trait;

use super::FakeHub;
use crate::hub_limit::HubBucket;
use crate::ports::huggingface::client::{HfClientPort, hub_file_url};
use crate::ports::huggingface::error::{HfPortError, HfPortResult};
use crate::ports::huggingface::snapshot::RepoSnapshot;
use crate::ports::huggingface::types::{
    HfFileInfo, HfQuantInfo, HfRepoInfo, HfSearchOptions, HfSearchResult,
};

/// The rate limit's refusal, `bucket` spent for two minutes.
const fn limited(bucket: HubBucket) -> HfPortError {
    HfPortError::RateLimited {
        bucket,
        resets_in: Duration::from_mins(2),
    }
}

impl FakeHub {
    /// [`FakeHub::refusal`]'s error, when it has one.
    fn refused(&self) -> HfPortResult<()> {
        self.refusal.map_or(Ok(()), |refusal| Err(refusal()))
    }

    /// At most `max_bytes` of the head held for `path` from byte `start`.
    fn held_head(
        &self,
        model_id: &str,
        path: &str,
        start: u64,
        max_bytes: u64,
    ) -> HfPortResult<Vec<u8>> {
        self.refused()?;
        if self.heads_limited || self.limited_heads.iter().any(|held| held == path) {
            return Err(limited(HubBucket::Resolvers));
        }
        let Some((_, head)) = self.heads.iter().find(|(held, _)| held == path) else {
            return Err(HfPortError::FileNotFound {
                model_id: model_id.to_owned(),
                path: path.to_owned(),
            });
        };
        let from = usize::try_from(start).unwrap_or(usize::MAX).min(head.len());
        let cap = usize::try_from(max_bytes).unwrap_or(usize::MAX);
        Ok(head[from..head.len().min(from.saturating_add(cap))].to_vec())
    }

    /// The snapshot of repository `id`, the request for it counted.
    fn asked(&self, id: &str) -> HfPortResult<&RepoSnapshot> {
        self.snapshots_asked.lock().unwrap().push(id.to_owned());
        self.refused()?;
        if self.api_limited {
            return Err(limited(HubBucket::Api));
        }
        self.repos
            .iter()
            .find(|repo| repo.model_id() == id)
            .ok_or_else(|| HfPortError::ModelNotFound {
                model_id: id.to_owned(),
            })
    }
}

#[async_trait]
impl HfClientPort for FakeHub {
    /// [`FakeHub::found`], as a page whose next cursor is `after-` and the
    /// cursor it was asked from (`first` for none).
    async fn search(&self, options: &HfSearchOptions) -> HfPortResult<HfSearchResult> {
        self.searches.lock().unwrap().push(options.clone());
        self.refused()?;
        if self.api_limited {
            return Err(limited(HubBucket::Api));
        }
        Ok(HfSearchResult {
            items: self.found.clone(),
            next_cursor: Some(format!(
                "after-{}",
                options.cursor.as_deref().unwrap_or("first")
            )),
        })
    }

    async fn snapshot(&self, model_id: &str) -> HfPortResult<RepoSnapshot> {
        self.asked(model_id).cloned()
    }

    async fn list_quantizations(&self, model_id: &str) -> HfPortResult<Vec<HfQuantInfo>> {
        Ok(self.asked(model_id)?.variants())
    }

    /// The repository's GGUF files, each with its digest.
    async fn list_gguf_files(&self, model_id: &str) -> HfPortResult<Vec<HfFileInfo>> {
        Ok(self
            .asked(model_id)?
            .files
            .iter()
            .filter(|file| {
                std::path::Path::new(&file.path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
            })
            .cloned()
            .collect())
    }

    async fn get_quantization_files(
        &self,
        model_id: &str,
        quantization: &str,
    ) -> HfPortResult<Vec<HfFileInfo>> {
        self.quantizations_asked
            .lock()
            .unwrap()
            .push(quantization.to_owned());
        self.asked(model_id)?.variant_files(quantization)
    }

    async fn get_commit_sha(&self, model_id: &str) -> HfPortResult<String> {
        Ok(self.asked(model_id)?.commit.clone())
    }

    async fn get_model_info(&self, model_id: &str) -> HfPortResult<HfRepoInfo> {
        Ok(self.asked(model_id)?.info.clone())
    }

    /// The head held for `path`, cut at `max_bytes`. With
    /// [`FakeHub::heads_limited`] every read is refused for the rate limit.
    async fn read_head(&self, model_id: &str, path: &str, max_bytes: u64) -> HfPortResult<Vec<u8>> {
        self.heads_asked
            .lock()
            .unwrap()
            .push((model_id.to_owned(), path.to_owned(), max_bytes));
        self.held_head(model_id, path, 0, max_bytes)
    }

    /// The head held for `path` from byte `start`, cut at `max_bytes`, as
    /// [`Self::read_head`].
    async fn read_range(
        &self,
        model_id: &str,
        path: &str,
        start: u64,
        max_bytes: u64,
    ) -> HfPortResult<Vec<u8>> {
        self.ranges_asked.lock().unwrap().push((
            model_id.to_owned(),
            path.to_owned(),
            start,
            max_bytes,
        ));
        self.held_head(model_id, path, start, max_bytes)
    }

    fn file_url(&self, model_id: &str, path: &str, revision: &str) -> String {
        self.served_at
            .clone()
            .unwrap_or_else(|| hub_file_url(model_id, path, revision))
    }

    async fn file_at(&self, model_id: &str, path: &str) -> HfPortResult<Option<HfFileInfo>> {
        Ok(self.asked(model_id)?.file(path).cloned())
    }
}
