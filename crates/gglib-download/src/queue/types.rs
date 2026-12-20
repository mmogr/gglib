//! Queue item types (internal implementation).
//!
//! These types are used internally by the queue state machine.
//! For API responses, use the DTO types from `gglib_core::download::queue`.

use std::path::PathBuf;
use std::sync::Arc;

use gglib_core::download::{CompletionKey, DownloadId, ShardInfo};
use gglib_core::ports::{Resolution, ResolvedFile};

use super::shard_group::ShardGroupId;

/// What an update's download is for: a model in the library, whose files it
/// brings to what its repository held as the download was resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Upgrade {
    /// The model whose row the download is registered in, instead of adding
    /// one.
    pub model_id: i64,
    /// The folder the model's file is in, for a model whose file was pointed
    /// elsewhere: no download made it, and nothing in it is replaced or
    /// deleted. The files there are kept for the model when they are what
    /// the download brings.
    pub beside: Option<PathBuf>,
}

/// A queued download item waiting to be processed.
///
/// This is an internal type for the queue state machine.
/// What a client is shown of it is a row, built in `rows`.
#[derive(Clone, Debug)]
pub(crate) struct QueuedItem {
    /// The download identifier.
    pub id: DownloadId,
    /// Links shards of the same model together for group operations.
    pub group_id: Option<ShardGroupId>,
    /// Shard-specific information if this is part of a sharded model.
    pub shard_info: Option<ShardInfo>,
    /// Stable artifact identity computed at enqueue time.
    /// Used for completion tracking and deduplication.
    pub completion_key: CompletionKey,
    /// The file fetched: its repository, the commit it is fetched at, its
    /// size and its SHA-256.
    pub file: ResolvedFile,
    /// The download the file is one of, as it was resolved: every file of
    /// it, and its repository's tags, which the model is registered with.
    pub download: Arc<Resolution>,
    /// The update the file's download is, or `None` for a download that adds
    /// a model.
    pub upgrade: Option<Upgrade>,
}

impl QueuedItem {
    /// Make the file part of `upgrade`.
    #[must_use]
    pub(crate) fn upgrading(mut self, upgrade: Option<&Upgrade>) -> Self {
        self.upgrade = upgrade.cloned();
        self
    }

    /// Create a new simple (non-sharded) queued download of one stand-in
    /// file.
    #[cfg(test)]
    pub(crate) fn new(id: DownloadId, completion_key: CompletionKey) -> Self {
        let file = ResolvedFile::stand_in("model.gguf", 1);
        Self {
            id,
            group_id: None,
            shard_info: None,
            completion_key,
            download: Arc::new(Resolution {
                label: "Q8_0".to_owned(),
                files: vec![file.clone()],
                is_sharded: false,
                tags: Vec::new(),
            }),
            file,
            upgrade: None,
        }
    }

    /// Create a new item for `file`, one of `download`'s, placed in its group
    /// by `shard_info`.
    pub(crate) fn new_shard(
        id: DownloadId,
        group_id: ShardGroupId,
        shard_info: ShardInfo,
        completion_key: CompletionKey,
        file: ResolvedFile,
        download: Arc<Resolution>,
    ) -> Self {
        Self {
            id,
            group_id: Some(group_id),
            shard_info: Some(shard_info),
            completion_key,
            file,
            download,
            upgrade: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gglib_core::download::CompletionKey;

    fn test_completion_key(id: &DownloadId) -> CompletionKey {
        CompletionKey::HfFile {
            repo_id: id.model_id().to_string(),
            revision: "test-revision".to_string(),
            filename_canon: "test-model.gguf".to_string(),
            quantization: id.quantization().map(ToString::to_string),
        }
    }

    #[test]
    fn test_queued_item_creation() {
        let id = DownloadId::new("model/test", Some("Q4_K_M"));
        let key = test_completion_key(&id);
        let item = QueuedItem::new(id.clone(), key);

        assert_eq!(item.id, id);
        assert!(item.shard_info.is_none());
        assert!(item.group_id.is_none());
    }

    #[test]
    fn test_queued_item_shard() {
        let id = DownloadId::new("model/test", Some("Q4_K_M"));
        let group_id = ShardGroupId::new("test-group");
        let shard_info = ShardInfo::new(0, 2, "shard-00001.gguf".to_string());
        let key = test_completion_key(&id);

        let file = ResolvedFile::stand_in("shard-00001.gguf", 1);
        let download = Arc::new(Resolution {
            label: "Q4_K_M".to_owned(),
            files: vec![file.clone()],
            is_sharded: true,
            tags: Vec::new(),
        });
        let item = QueuedItem::new_shard(id, group_id.clone(), shard_info, key, file, download);

        assert!(item.shard_info.is_some());
        assert_eq!(item.group_id.as_ref(), Some(&group_id));
    }
}
