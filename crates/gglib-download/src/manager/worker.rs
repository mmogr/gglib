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

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use gglib_core::download::{DownloadError, DownloadId};
use gglib_core::ports::{
    DownloadManagerConfig, HfClientPort, ResolvedFile, ServedFilesPort, served_refusal,
};

use crate::executor::{
    DownloadPlan, FileProgress, Landed, NoticeCallback, ProgressCallback, ReplaceGuard, RoomCheck,
    download_file,
};

use super::paths::DownloadDestination;
use super::swap::LandedFile;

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
    /// What says whether a model being served uses a file, when the manager
    /// has been handed it: a file one uses is not replaced.
    pub served: Option<Arc<dyn ServedFilesPort>>,
}

/// A download job to be executed by the worker.
///
/// This is a value type containing all information needed to execute
/// a download, with no references back to the manager.
pub(crate) struct DownloadJob {
    /// The download ID.
    pub id: DownloadId,
    /// The file fetched: the repository it is fetched from, the download's
    /// own or an image model's companion's, the commit it is fetched at,
    /// and its size, which sizes the bar before the first byte arrives.
    pub file: ResolvedFile,
    /// Planned destination (model directory + files).
    pub destination: DownloadDestination,
    /// Asked whether the disk has room before the file is fetched, for a file
    /// of an update.
    pub room: Option<RoomCheck>,
    /// Cancellation token for this job.
    pub cancel: CancellationToken,
    /// Progress sender for this job.
    pub progress_tx: watch::Sender<ProgressUpdate>,
}

/// Progress update sent through the watch channel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProgressUpdate {
    /// How far the job's file has got.
    pub progress: FileProgress,
    /// A note standing in for progress while there is none to show, e.g. a
    /// reconnect after a quiet connection.
    pub notice: Option<String>,
}

impl ProgressUpdate {
    /// Take the file's latest progress.
    ///
    /// A notice is dropped once bytes arrive again, on disk or off the
    /// network: it stood in for progress, and now there is some. A reading
    /// with nothing new keeps it.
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

/// A job's file, verified.
#[derive(Debug, Clone)]
pub(crate) struct CompletedJob {
    /// Where the file goes, and whether it is there or staged.
    pub file: LandedFile,
    /// Repository ID for model registration.
    pub repo_id: String,
    /// The label of the variant downloaded, for model registration: what
    /// the download's ID names; `None` when it names none.
    pub variant_label: Option<String>,
}

impl CompletedJob {
    /// `file`, of the download `id`.
    pub(super) fn of(id: &DownloadId, file: LandedFile) -> Self {
        Self {
            file,
            repo_id: id.model_id().to_string(),
            variant_label: id.quantization().map(str::to_owned),
        }
    }
}

/// Run a download job to completion.
///
/// This function executes the full download pipeline:
/// 1. Ensures destination directory exists
/// 2. Brings the file to the disk, verified, with progress reporting
///
/// Nothing at the destination is replaced: the manager puts a download's
/// files in place together, once every one is verified.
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

    // Step 2: Bring the file to the disk, with cancellation support
    let path = job
        .destination
        .primary_path()
        .ok_or_else(|| DownloadError::other("No files in download"))?;
    let landed = execute_download(&job, deps).await?;

    // Step 3: Prepare result with metadata for manager
    Ok(CompletedJob::of(&job.id, LandedFile { path, landed }))
}

/// Execute the actual file download with progress and cancellation.
async fn execute_download(job: &DownloadJob, deps: &WorkerDeps) -> Result<Landed, DownloadError> {
    let (progress_callback, notice_callback) = callbacks(&job.progress_tx);

    // A job is one file of its download.
    let Some(file) = job.destination.files.first() else {
        return Err(DownloadError::other("No files in download"));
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

/// The two sinks of a file being worked on, both onto its watch channel: its
/// progress, and a transient note that carries none of its own, such as a
/// reconnect after a quiet connection, which is shown on the download's row
/// until bytes arrive again.
pub(super) fn callbacks(
    progress_tx: &watch::Sender<ProgressUpdate>,
) -> (ProgressCallback, NoticeCallback) {
    let (progress, notice) = (progress_tx.clone(), progress_tx.clone());
    (
        // send_modify avoids clone and is infallible
        Arc::new(move |update: FileProgress| progress.send_modify(|state| state.advance(update))),
        Arc::new(move |message: &str| notice.send_modify(|state| state.note(message))),
    )
}

/// The plan that fetches `file` of `job`: from the repository the file
/// comes from, which is the download's own or an image model's companion's,
/// at the commit it was resolved at, into the job's destination, checked
/// against its SHA-256. One to replace a file of other bytes there is
/// fetched only while no model being served uses that file
/// ([`may_be_replaced`]). The Hub's rate limit
/// is kept in the manager's gate, the one its Hub client keeps.
pub(super) fn plan_for<'a>(
    job: &'a DownloadJob,
    file: &'a str,
    deps: &'a WorkerDeps,
    progress: ProgressCallback,
    notice: NoticeCallback,
) -> DownloadPlan<'a> {
    DownloadPlan {
        repo_id: &job.file.repo,
        revision: &job.file.commit,
        destination: &job.destination.model_dir,
        file,
        token: deps.config.hf_token.as_deref(),
        progress: Some(progress),
        notice: Some(notice),
        size: job.file.size,
        recorded: job.file.recorded.as_ref(),
        sha256: &job.file.sha256,
        cancel: Some(job.cancel.clone()),
        gate: &deps.config.hub_gate,
        connections: deps.config.download_connections,
        replace_guard: deps.served.clone().map(replace_guard),
        room: job.room.clone(),
    }
}

/// [`may_be_replaced`], as a fetch asks it.
fn replace_guard(served: Arc<dyn ServedFilesPort>) -> ReplaceGuard {
    Arc::new(move |path: PathBuf| {
        let served = Arc::clone(&served);
        Box::pin(async move { may_be_replaced(served.as_ref(), &path).await })
    })
}

/// Whether the file at `path` may be replaced or deleted: not while a model
/// being served uses it, as `served` answers.
///
/// # Errors
///
/// The sentence it is refused with, in the words [`served_refusal`] gives.
pub(super) async fn may_be_replaced(
    served: &dyn ServedFilesPort,
    path: &Path,
) -> Result<(), String> {
    let Some(model) = served.served_model_using(path).await else {
        return Ok(());
    };
    let file = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    Err(served_refusal(&file, &model))
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
