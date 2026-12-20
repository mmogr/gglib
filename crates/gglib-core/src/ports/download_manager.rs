//! Download manager port definition.
//!
//! This port defines the public interface for the download subsystem.
//! It abstracts away all implementation details (the HTTP transport,
//! cancellation tokens, `HuggingFace` client) behind a clean async API.
//!
//! # Design
//!
//! - Only core download domain types in signatures
//! - No transport types, `CancellationToken`, or HF types leak through
//! - Consistent with other ports (`HfClientPort`, `McpServerRepository`)

use async_trait::async_trait;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::download::{DownloadError, DownloadId, QueueSnapshot};
use crate::hub_limit::HubGate;
use crate::ports::ServedFilesPort;

/// The connections a file is fetched over by the daemon and the CLI.
///
/// What was measured, on one line on 2026-12-10: a script outside gglib
/// asking one signed address on the Hub's CDN for 16 ranges at once was as
/// fast as Hugging Face's Xet client, where one connection ran at 13 to
/// 22 MB/s.
pub const DESKTOP_DOWNLOAD_CONNECTIONS: usize = 16;

/// Reads the bytes free on the disk a path is on.
type ReadFree = dyn Fn(&Path) -> Option<u64> + Send + Sync;

/// Answers the bytes free on the disk a path is on; `None` when that cannot
/// be read.
#[derive(Clone)]
pub struct FreeBytes(Arc<ReadFree>);

impl FreeBytes {
    /// What `read` answers for a path.
    pub fn new(read: impl Fn(&Path) -> Option<u64> + Send + Sync + 'static) -> Self {
        Self(Arc::new(read))
    }

    /// The bytes free on the disk `path` is on.
    #[must_use]
    pub fn on_disk_of(&self, path: &Path) -> Option<u64> {
        (self.0)(path)
    }
}

impl fmt::Debug for FreeBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FreeBytes")
    }
}

/// Configuration for creating a download manager.
///
/// Contains paths and limits that the download manager needs.
/// Infrastructure-specific options are handled internally.
#[derive(Debug, Clone)]
pub struct DownloadManagerConfig {
    /// A directory every download goes under, whatever is stored: for a
    /// caller that keeps its downloads in a directory of its own, as a test
    /// does.
    ///
    /// With `None` each download asks
    /// [`resolve_models_dir`](crate::paths::resolve_models_dir) for the
    /// directory as it starts, and what resolved as the manager was built is
    /// not kept.
    pub models_directory: Option<PathBuf>,
    /// How many downloads may wait. The bootstrap reads the stored
    /// `max_download_queue_size` into it as the manager is built.
    pub max_queue_size: u32,
    /// `HuggingFace` authentication token (for private repos).
    pub hf_token: Option<String>,
    /// Where the Hub's rate limit is kept: a file is not asked for while the
    /// allowance it counts against is closed. The bootstrap hands the
    /// manager the gate its Hub client keeps, so a limit either meets
    /// closes it for both.
    pub hub_gate: Arc<HubGate>,
    /// How many connections a large file is fetched over at once. One, the
    /// default, fetches it over one connection; the daemon and the CLI ask
    /// for [`DESKTOP_DOWNLOAD_CONNECTIONS`]. Zero is taken for one.
    pub download_connections: usize,
    /// What says how much room a disk has, which an update asks before it
    /// fetches a file beside the one it is to replace. `None`, the default,
    /// asks nothing and fetches.
    pub free_bytes: Option<FreeBytes>,
}

impl Default for DownloadManagerConfig {
    fn default() -> Self {
        Self {
            models_directory: None,
            max_queue_size: crate::settings::DEFAULT_DOWNLOAD_QUEUE_SIZE,
            hf_token: None,
            hub_gate: Arc::default(),
            download_connections: 1,
            free_bytes: None,
        }
    }
}

impl DownloadManagerConfig {
    /// Set the `HuggingFace` token.
    #[must_use]
    pub fn with_hf_token(mut self, token: Option<String>) -> Self {
        self.hf_token = token;
        self
    }
}

/// Port for managing downloads.
///
/// This is the main interface for the download subsystem. Implementations
/// handle all the complexity of queuing, progress tracking, cancellation,
/// and model registration internally.
///
/// # Usage
///
/// ```ignore
/// let manager: Arc<dyn DownloadManagerPort> = /* ... */;
///
/// // Queue a download
/// let id = Arc::clone(&manager)
///     .queue_smart("unsloth/Llama-3-GGUF".to_string(), Some("Q4_K_M".to_string()), None)
///     .await?;
///
/// // Check status
/// let snapshot = manager.get_queue_snapshot().await?;
///
/// // Cancel if needed
/// manager.cancel_download(&id).await?;
/// ```
#[async_trait]
pub trait DownloadManagerPort: Send + Sync {
    /// Queue a download, choosing its variant when none is named.
    ///
    /// A variant the library holds is brought up to date in its own row, as
    /// [`Self::queue_upgrade`] does: it is the library's when the model's
    /// first weights file is still in the repository, in that variant.
    ///
    /// A named variant is looked up by its label. With none named, the
    /// largest quantized variant that fits `budget_bytes` is taken
    /// ([`pick_variant`](crate::download::pick_variant)); with no budget,
    /// the smallest variant.
    ///
    /// # Arguments
    ///
    /// * `repo_id` - `HuggingFace` repository ID (e.g., "unsloth/Llama-3-GGUF")
    /// * `quantization` - Optional variant label (e.g., "`Q4_K_M`", "`Q8_0`")
    /// * `budget_bytes` - The memory a variant must fit when none is named:
    ///   the figure a launch fits its context against, a GPU's memory or
    ///   with no GPU the share of RAM a load spends. `None` when a load has
    ///   none (a GPU whose memory cannot be read).
    ///
    /// # Returns
    ///
    /// The download's ID: the row to watch in the queue snapshot, and the
    /// entry to read once it has ended. A request for a download already
    /// waiting or running answers that download's ID and queues nothing.
    async fn queue_smart(
        self: Arc<Self>,
        repo_id: String,
        quantization: Option<String>,
        budget_bytes: Option<u64>,
    ) -> Result<DownloadId, DownloadError>;

    /// Queue the download that brings model `model_id`'s files to what its
    /// repository holds now, in the model's own row, and in the folder its
    /// download made when the model's file is still there.
    ///
    /// The variant is found by the model's files, and by its stored label
    /// where they are gone
    /// ([`RepoSnapshot::stored_variant`](super::huggingface::RepoSnapshot::stored_variant)).
    /// A file on disk that is as the Hub lists it is kept, and so is an image
    /// model's component that is as it was recorded; the rest is fetched.
    /// Nothing is replaced until every file is in and verified, and then the
    /// files are replaced together. The model's old weights and projector
    /// that the repository has no more are deleted, unless a model uses them.
    ///
    /// It is a download like any other: its row is in the queue snapshot,
    /// and [`Self::cancel_download`] stops it.
    ///
    /// Returns the download's ID.
    ///
    /// # Errors
    ///
    /// Before anything is queued: not found for a model that is not there and
    /// for a variant the repository does not have, and a conflict for a model
    /// that did not come from the Hub, for one whose files are another
    /// model's by now, and for a download of the same files already waiting
    /// or running ([`DownloadError::AlreadyQueued`]).
    async fn queue_upgrade(self: Arc<Self>, model_id: i64) -> Result<DownloadId, DownloadError>;

    /// Hand over what tells whether a model being served uses a file, which
    /// a download asks before it replaces or deletes one. Once, where the runtime that
    /// serves models is built; until then nothing is served. A manager that
    /// replaces no file ignores it.
    fn bind_served_files(&self, served: Arc<dyn ServedFilesPort>) {
        let _ = served;
    }

    /// Get a snapshot of the current queue state.
    ///
    /// Returns all queued, active, and recently completed/failed downloads.
    /// This is used by UIs to display download status.
    async fn get_queue_snapshot(&self) -> Result<QueueSnapshot, DownloadError>;

    /// Cancel a download: every file of it.
    ///
    /// A download waiting, or between two of its files, ends at once with a
    /// cancelled outcome. One with a file being fetched has that transfer
    /// told to stop, and ends cancelled when it has.
    ///
    /// A cancel can come too late and still be answered `Ok`: once the
    /// download's last file is on disk and its model is being registered,
    /// or once a file of it has failed, the download ends completed or
    /// failed as it was going to.
    ///
    /// Returns an error when the download is neither waiting nor running;
    /// the outcome of one that has already ended is left as it is.
    async fn cancel_download(&self, id: &DownloadId) -> Result<(), DownloadError>;

    /// Cancel all active and queued downloads, each as
    /// [`Self::cancel_download`] does, so each leaves its own cancelled
    /// outcome.
    ///
    /// This is used during application shutdown or when the user
    /// wants to clear the queue.
    async fn cancel_all(&self) -> Result<(), DownloadError>;

    // ─────────────────────────────────────────────────────────────────────────
    // Queue management operations
    // ─────────────────────────────────────────────────────────────────────────

    /// Take a download off the queue.
    ///
    /// A download waiting or running is cancelled, as
    /// [`Self::cancel_download`] does. One that has already ended has its
    /// outcome dropped from the snapshot's `finished`. Returns an error when
    /// it is neither.
    async fn remove_from_queue(&self, id: &DownloadId) -> Result<(), DownloadError>;

    /// Reorder a waiting download to a new position in the queue.
    ///
    /// Positions are 1-based and count downloads, as the snapshot numbers
    /// them: a running download holds position 1 and the first waiting one
    /// is at 2; with nothing running the first waiting one is at 1. A
    /// download moves with all of its files, and never ahead of the running
    /// one. Returns the actual position assigned (may differ if the
    /// requested position is out of bounds).
    async fn reorder_queue(&self, id: &DownloadId, new_position: u32)
    -> Result<u32, DownloadError>;

    /// Update the maximum queue size.
    ///
    /// Downloads already in queue are not affected, but new downloads
    /// may be rejected if the queue is at capacity.
    async fn set_max_queue_size(&self, size: u32) -> Result<(), DownloadError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a caller that asks for more connections gets them: the phone,
    /// and anything else built from the default, fetches over one.
    #[test]
    fn a_download_manager_fetches_over_one_connection_by_default() {
        assert_eq!(DownloadManagerConfig::default().download_connections, 1);
    }
}
