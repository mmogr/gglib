//! Tests for the duplicate-enqueue guard in `enqueue_group`, which every
//! request queues through.
//!
//! Kept out of `mod.rs`: the port stubs a real `DownloadManagerImpl` needs
//! are bulky and self-contained.

use super::*;
use async_trait::async_trait;
use gglib_core::RepositoryError;
use gglib_core::ports::huggingface::fake_hub::{FakeHub, hub_file};
use gglib_core::ports::{CompletedDownload, ModelRegistrarPort, NoopEmitter, RegisteredDownload};

const REPO: &str = "owner/repo";

/// A Hub whose [`REPO`] holds exactly one single-file `Q8_0` variant, whose
/// head is not held: it is downloaded as a chat model's.
fn one_quant() -> FakeHub {
    FakeHub::repo(REPO, vec![hub_file("model-Q8_0.gguf", 1_024, "w-oid")])
}

pub(super) struct NoRegistrar;

#[async_trait]
impl ModelRegistrarPort for NoRegistrar {
    async fn library(&self) -> Result<Vec<gglib_core::domain::LibraryModel>, RepositoryError> {
        Ok(Vec::new())
    }

    async fn register_model(
        &self,
        _download: &CompletedDownload,
        _into: Option<i64>,
    ) -> Result<RegisteredDownload, RepositoryError> {
        unimplemented!("nothing completes in these tests")
    }
}

fn test_manager() -> DownloadManagerImpl {
    DownloadManagerImpl::new(
        Arc::new(NoRegistrar),
        Arc::new(one_quant()),
        Arc::new(NoopEmitter::new()),
        DownloadManagerConfig::default(),
        Arc::new(gglib_core::ports::NoopGgufParser),
    )
}

/// Move the head of the pending queue into `active`, as the runner does.
async fn start_head(manager: &DownloadManagerImpl) -> DownloadId {
    let item = manager
        .queue
        .write()
        .await
        .dequeue()
        .expect("something must be pending");
    let id = item.id.clone();
    manager.active.lock().await.insert(
        id.clone(),
        ActiveJob {
            lease: LeaseId(1),
            cancel: CancellationToken::new(),
            item,
            phase: DownloadPhase::Downloading,
        },
    );
    id
}

/// The reported bug: the first request had already started downloading, so
/// `Queue::is_queued` (pending only) stopped matching and every retry of
/// `gglib model download` appended another copy of the same model.
#[tokio::test]
async fn repeat_request_while_active_attaches_instead_of_duplicating() {
    let manager = test_manager();

    manager
        .queue_download_smart(REPO, Some("Q8_0".to_string()), None)
        .await
        .expect("first queue");
    let active_id = start_head(&manager).await;
    assert_eq!(manager.queue.read().await.pending_len(), 0);

    let again = manager
        .queue_download_smart(REPO, Some("Q8_0".to_string()), None)
        .await
        .expect("a repeat request attaches rather than failing");

    assert_eq!(again, active_id, "must attach to the live download");
    assert_eq!(
        manager.queue.read().await.pending_len(),
        0,
        "the repeat request must not append a second entry"
    );
}

/// The pending case was already guarded by `check_not_queued`, which failed
/// the call. It now attaches too, so re-running the command is uniformly
/// safe rather than depending on whether the download had started yet.
#[tokio::test]
async fn repeat_request_while_pending_attaches_instead_of_duplicating() {
    let manager = test_manager();

    manager
        .queue_download_smart(REPO, Some("Q8_0".to_string()), None)
        .await
        .expect("first queue");
    assert_eq!(manager.queue.read().await.pending_len(), 1);

    manager
        .queue_download_smart(REPO, Some("Q8_0".to_string()), None)
        .await
        .expect("a repeat request attaches rather than failing");

    assert_eq!(
        manager.queue.read().await.pending_len(),
        1,
        "the repeat request must not append a second entry"
    );
}

/// A repeat request, a repair of a model already being fetched among them,
/// attaches while the download is pending and while it is active, and
/// leaves the download its files carry, which the model is registered from,
/// as the first request resolved it.
#[tokio::test]
async fn a_repeat_request_leaves_the_files_kept_for_registration() {
    let manager = test_manager();
    let request = || manager.queue_download_smart(REPO, Some("Q8_0".to_string()), None);

    let first = request().await.expect("first");
    let resolved = Arc::clone(
        &manager
            .queue
            .read()
            .await
            .pending_items()
            .next()
            .expect("the first request's file")
            .download,
    );
    let again = request().await;
    assert_eq!(again.expect("attaches while pending"), first);
    assert_eq!(manager.queue.read().await.pending_len(), 1);

    let active_id = start_head(&manager).await;
    let again = request().await;
    assert_eq!(again.expect("attaches while active"), active_id);

    assert_eq!(
        manager.queue.read().await.pending_len(),
        0,
        "a repeat request may not queue the running download again"
    );
    let running = manager.active.lock().await[&first].item.download.clone();
    assert!(
        Arc::ptr_eq(&running, &resolved),
        "an attach must not replace the download the file carries"
    );
}

/// Why the guard checks `active` and `pending` by hand rather than asking
/// whether the queue knows the id at all: a check that also matched *failed*
/// downloads would make a failure permanently un-retryable.
#[tokio::test]
async fn a_failed_download_can_still_be_requeued() {
    let manager = test_manager();

    manager
        .queue_download_smart(REPO, Some("Q8_0".to_string()), None)
        .await
        .expect("first queue");
    {
        let mut queue = manager.queue.write().await;
        let item = queue.dequeue().expect("something must be pending");
        queue.record_outcome(
            &item.id,
            DownloadOutcome::Failed {
                error: "network died".to_string(),
            },
        );
    }
    assert_eq!(manager.queue.read().await.pending_len(), 0);

    manager
        .queue_download_smart(REPO, Some("Q8_0".to_string()), None)
        .await
        .expect("a failed download must stay re-queueable");

    assert_eq!(
        manager.queue.read().await.pending_len(),
        1,
        "retry after failure must enqueue again"
    );
    assert!(
        manager.queue.read().await.finished().is_empty(),
        "and the retry starts without the old failure"
    );
}
