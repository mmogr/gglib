//! Download worker pipeline.
//!
//! This module contains the core download execution logic, isolated from
//! the queue orchestration. The worker operates on value types and cloned
//! Arc dependencies, with no access to the manager's queue locks.
//!
//! # Design Principles
//!
//! - Worker receives a `DownloadJob` (value type) and `WorkerDeps` (cloned Arcs)
//! - Worker only writes to `watch::Sender`, progress and notes alike, and never emits events
//! - Cancellation is handled via `tokio::select!` around IO operations
//! - Registration is deferred to the manager after shard group completion

use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use gglib_core::download::{DownloadError, DownloadId};
use gglib_core::ports::{DownloadManagerConfig, HfClientPort};

use crate::executor::{DownloadPlan, FileProgress, download_file};
use crate::queue::Upgrade;

use super::paths::DownloadDestination;

/// Dependencies for the download worker.
///
/// The worker operates independently of the manager's state: what it has to
/// say, progress or a note, it writes to the job's `watch::Sender`.
#[derive(Clone)]
pub(crate) struct WorkerDeps {
    /// Configuration: the Hub token the transfer asks with. Where the file
    /// goes is the job's `destination`.
    pub config: DownloadManagerConfig,
    /// The Hub the download was resolved on, which says where each of its
    /// files is fetched from ([`HfClientPort::file_url`]).
    pub hub: Arc<dyn HfClientPort>,
}

/// A download job to be executed by the worker.
///
/// This is a value type containing all information needed to execute
/// a download, with no references back to the manager.
pub(crate) struct DownloadJob {
    /// The download ID.
    pub id: DownloadId,
    /// The repository the file is fetched from: the download's own, or an
    /// image model's companion's.
    pub repo: String,
    /// Planned destination (model directory + files).
    pub destination: DownloadDestination,
    /// Git revision/tag/commit (e.g., "main", "v1.0", SHA).
    pub revision: Option<String>,
    /// Cancellation token for this job.
    pub cancel: CancellationToken,
    /// Progress sender for this job.
    pub progress_tx: watch::Sender<ProgressUpdate>,
    /// The file's size from HF metadata, if known. It sizes the bar before
    /// the first byte arrives.
    pub expected_size: Option<u64>,
    /// The upgrade the file's download is: the file is fetched again at its
    /// commit, over the copy on disk. `None` fetches `main`, and keeps a
    /// file already there.
    pub upgrade: Option<Upgrade>,
}

/// Progress update sent through the watch channel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProgressUpdate {
    /// How far the job's file has got.
    pub progress: FileProgress,
    /// A note standing in for progress while there is none to show, e.g. the
    /// accelerator's environment being prepared.
    pub notice: Option<String>,
}

impl ProgressUpdate {
    /// Take the file's latest progress.
    ///
    /// A notice is dropped once bytes arrive again, on disk or off the
    /// network: it stood in for progress, and now there is some. A count
    /// that falls is the announced restart, so the notice that announced it
    /// stays.
    pub(crate) fn advance(&mut self, progress: FileProgress) {
        if progress.bytes > self.progress.bytes || progress.wire > self.progress.wire {
            self.notice = None;
        }
        self.progress = progress;
    }

    /// Take a note on the file. It is shown in place of progress until
    /// bytes arrive again.
    pub(crate) fn note(&mut self, message: &str) {
        self.notice = Some(message.to_string());
    }
}

/// Result of a successful download.
#[derive(Debug, Clone)]
pub(crate) struct CompletedJob {
    /// Path to the primary downloaded file.
    pub primary_path: PathBuf,
    /// All downloaded file paths.
    pub all_paths: Vec<PathBuf>,
    /// Repository ID for model registration.
    pub repo_id: String,
    /// Commit SHA for model registration.
    pub commit_sha: String,
    /// The label of the variant downloaded, for model registration: what
    /// the download's ID names; `None` when it names none.
    pub variant_label: Option<String>,
    /// List of file names downloaded.
    pub files: Vec<String>,
}

/// Percent-encode a revision string to safely use in `model_key`.
///
/// Encodes characters that could cause ambiguity in the key format:
/// - `/` → `%2F` (branch names like `feature/branch`)
/// - `#` → `%23` (could conflict with filename delimiter)
/// - `@` → `%40` (could conflict with revision delimiter)
///
/// Uses proper UTF-8 byte encoding for all non-ASCII characters.
fn percent_encode_revision(revision: &str) -> String {
    let mut out = String::new();
    for b in revision.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b'/' => out.push_str("%2F"),
            b'#' => out.push_str("%23"),
            b'@' => out.push_str("%40"),
            b => write!(&mut out, "%{b:02X}").unwrap(),
        }
    }
    out
}

/// Run a download job to completion.
///
/// This function executes the full download pipeline:
/// 1. Ensures destination directory exists
/// 2. Downloads files with progress reporting
///
/// Progress is reported through `job.progress_tx` only; no events are emitted.
/// The meter task (spawned by the manager) samples it and publishes the queue.
/// Model registration is deferred to the manager after all shards complete.
///
/// # Cancellation
///
/// The job can be cancelled via `job.cancel`. When cancelled, this returns
/// `Err(DownloadError::Cancelled)`.
pub(crate) async fn run_job(
    job: DownloadJob,
    deps: &WorkerDeps,
) -> Result<CompletedJob, DownloadError> {
    // Step 1: Ensure destination directory exists
    job.destination.ensure_dir()?;

    // Step 2: Execute download with cancellation support
    let download_result = execute_download(&job, deps).await;

    // Handle cancellation or errors
    let () = download_result?;

    // Step 3: Prepare result with metadata for manager
    completed(&job)
}

/// What the manager registers `job`'s file with, once it is on disk.
///
/// The revision recorded is an upgrade's commit as it is, and otherwise the
/// one the job names, or `main`, with a `rev:` mark.
pub(super) fn completed(job: &DownloadJob) -> Result<CompletedJob, DownloadError> {
    let primary_path = job
        .destination
        .primary_path()
        .ok_or_else(|| DownloadError::other("No files in download"))?;
    let all_paths = job.destination.all_paths();

    // Extract metadata from download ID
    let repo_id = job.id.model_id().to_string();
    let commit_sha = match (&job.upgrade, &job.revision) {
        (Some(upgrade), _) => upgrade.commit.clone(),
        (None, Some(r)) => format!("rev:{}", percent_encode_revision(r)),
        (None, None) => "rev:main".to_string(),
    };
    let variant_label = job.id.quantization().map(str::to_owned);

    Ok(CompletedJob {
        primary_path,
        all_paths,
        repo_id,
        commit_sha,
        variant_label,
        files: job.destination.files.clone(),
    })
}

/// Execute the actual file download with progress and cancellation.
async fn execute_download(job: &DownloadJob, deps: &WorkerDeps) -> Result<(), DownloadError> {
    // Create progress callback that updates watch channel
    let progress_tx = job.progress_tx.clone();
    let progress_callback: crate::cli_exec::ProgressCallback =
        Arc::new(move |progress: FileProgress| {
            // send_modify avoids clone and is infallible
            progress_tx.send_modify(|state| state.advance(progress));
        });

    // Notice callback: a transient note that carries no byte progress of its
    // own — e.g. the accelerator being unavailable and the transfer falling
    // back. It rides the watch channel beside the progress, and is shown on
    // the download's row until bytes arrive again.
    let notice_tx = job.progress_tx.clone();
    let notice_callback: crate::cli_exec::NoticeCallback = Arc::new(move |message: &str| {
        notice_tx.send_modify(|state| state.note(message));
    });

    // A job is one file of its download.
    let Some(file) = job.destination.files.first() else {
        return Ok(());
    };

    let plan = plan_for(job, file, deps, progress_callback, notice_callback);
    let url = deps.hub.file_url(plan.repo_id, plan.file, plan.revision);

    // The transfer carries the job's token and answers `Cancelled` itself,
    // once the bytes it has are flushed to the `.part` file. Racing the token
    // against it here would drop the transfer mid-flush and announce the
    // cancellation while the `.part` is still short: the next attempt then
    // resumes from a length the late flush goes on to extend.
    download_file(&plan, &url).await
}

/// The plan that fetches `file` of `job`: from the repository the file
/// comes from, which is the download's own or an image model's companion's,
/// on `main`, into the job's destination. An upgrade's file is fetched at
/// its commit, and fetched again though it is on disk. The Hub's rate limit
/// is kept in the manager's gate, the one its Hub client keeps.
pub(super) fn plan_for<'a>(
    job: &'a DownloadJob,
    file: &'a str,
    deps: &'a WorkerDeps,
    progress: crate::cli_exec::ProgressCallback,
    notice: crate::cli_exec::NoticeCallback,
) -> DownloadPlan<'a> {
    DownloadPlan {
        repo_id: &job.repo,
        revision: job
            .upgrade
            .as_ref()
            .map_or("main", |upgrade| upgrade.commit.as_str()),
        destination: &job.destination.model_dir,
        file,
        token: deps.config.hf_token.as_deref(),
        force: job.upgrade.is_some(),
        progress: Some(progress),
        notice: Some(notice),
        expected_size: job.expected_size,
        cancel: Some(job.cancel.clone()),
        gate: &deps.config.hub_gate,
        connections: deps.config.download_connections,
    }
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
