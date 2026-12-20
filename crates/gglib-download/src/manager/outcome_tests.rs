//! How a download's ending is recorded and announced.

use async_trait::async_trait;
use gglib_core::RepositoryError;
use gglib_core::ports::{CompletedDownload, ModelRegistrarPort, RegisteredDownload};

use super::super::duplicate_guard_tests::NoRegistrar;
use super::super::group_registration_tests::RecordingRegistrar;
use super::super::test_support::{End, run_next};
use super::super::*;
use super::tests::{ID, REPO, failed, queued};

/// A registrar the database refuses.
struct FailingRegistrar;

#[async_trait]
impl ModelRegistrarPort for FailingRegistrar {
    async fn library(&self) -> Result<Vec<gglib_core::domain::LibraryModel>, RepositoryError> {
        Ok(Vec::new())
    }

    async fn register_model(
        &self,
        _download: &CompletedDownload,
        _into: Option<i64>,
    ) -> Result<RegisteredDownload, RepositoryError> {
        Err(RepositoryError::Storage("disk full".to_string()))
    }
}

/// A download that ends well is gone from the rows, in the finished list
/// with its message, and announced once.
#[tokio::test]
async fn a_completed_download_is_recorded_with_its_message() {
    let f = queued(Arc::new(RecordingRegistrar::default())).await;

    run_next(&f.manager, End::OnDisk).await;
    let between = f.manager.get_queue_snapshot().await.unwrap();
    assert!(between.finished.is_empty(), "a file is not the download");
    assert!(
        f.manager
            .meters()
            .contains_key(&DownloadId::new(REPO, Some("zeta.Q8_0")))
    );
    run_next(&f.manager, End::OnDisk).await;

    let last = f.recorded.snapshots().pop().unwrap();
    assert!(last.is_idle());
    let [ended] = &last.finished[..] else {
        panic!("one finished download, not {:?}", last.finished);
    };
    assert_eq!((ended.id.as_str(), ended.title.as_str()), (ID, ID));
    let DownloadOutcome::Completed {
        message: Some(message),
    } = &ended.outcome
    else {
        panic!("completed with a message, not {:?}", ended.outcome);
    };
    assert!(
        message.ends_with("with its projector mmproj-F16.gguf"),
        "{message}"
    );
    let endings = f.recorded.endings();
    assert!(
        matches!(&endings[..], [DownloadEvent::DownloadCompleted { id, text }] if id == ID && text.ends_with(message.as_str()) && *text == ended.text),
        "{endings:?}"
    );
    assert!(
        f.manager.meters().is_empty(),
        "the meter goes with the download"
    );

    // The run's summary names the download as its row did.
    let named: Vec<String> = f
        .recorded
        .events()
        .into_iter()
        .filter_map(|event| match event {
            DownloadEvent::QueueRunComplete { summary } => Some(summary.items),
            _ => None,
        })
        .flatten()
        .map(|item| item.display_name)
        .collect();
    assert_eq!(named, [ID]);
}

/// The reader refused the weights and the registrar added them all the same:
/// the download completed, and the one text every surface prints names the
/// file and gives the reader's reason, on the snapshot and as an event.
#[tokio::test]
async fn weights_the_reader_refused_complete_with_the_file_and_the_reason() {
    let registrar = RecordingRegistrar {
        metadata_refusal: Some("Invalid GGUF format: no magic".to_string()),
        ..Default::default()
    };
    let f = queued(Arc::new(registrar)).await;

    run_next(&f.manager, End::OnDisk).await;
    run_next(&f.manager, End::OnDisk).await;

    let served = f.manager.get_queue_snapshot().await.unwrap();
    let [ended] = &served.finished[..] else {
        panic!("one finished download, not {:?}", served.finished);
    };
    assert!(
        matches!(ended.outcome, DownloadOutcome::Completed { .. }),
        "{:?}",
        ended.outcome
    );
    assert!(
        ended.text.ends_with(
            ". zeta.Q8_0.gguf was added without its details: Invalid GGUF format: no magic"
        ),
        "{}",
        ended.text
    );
    let endings = f.recorded.endings();
    assert!(
        matches!(&endings[..], [DownloadEvent::DownloadCompleted { id, text }] if id == ID && *text == ended.text),
        "{endings:?}"
    );
}

/// The files are on disk and the library refused the model: that is a
/// failed download, on the snapshot and as an event, and not a completed
/// one.
#[tokio::test]
async fn a_registration_error_is_a_failed_outcome() {
    let f = queued(Arc::new(FailingRegistrar)).await;

    run_next(&f.manager, End::OnDisk).await;
    run_next(&f.manager, End::OnDisk).await;

    let served = f.manager.get_queue_snapshot().await.unwrap();
    assert!(served.is_idle());
    let [ended] = &served.finished[..] else {
        panic!("one finished download, not {:?}", served.finished);
    };
    assert_eq!(ended.id, ID);
    assert_eq!(
        ended.outcome,
        failed("Registration failed: Storage error: disk full")
    );
    let endings = f.recorded.endings();
    assert!(
        matches!(&endings[..], [DownloadEvent::DownloadFailed { id, text }] if id == ID && text.contains("Registration failed") && *text == ended.text),
        "{endings:?}"
    );
}

#[tokio::test]
async fn a_failed_file_is_a_failed_outcome_and_a_cancelled_one_cancelled() {
    for (end, outcome) in [
        (End::Failed, failed("Network error: connection reset")),
        (End::Cancelled, DownloadOutcome::Cancelled),
    ] {
        let f = queued(Arc::new(NoRegistrar)).await;

        run_next(&f.manager, end).await;

        let last = f.recorded.snapshots().pop().unwrap();
        let ended: Vec<_> = last
            .finished
            .iter()
            .map(|f| (f.id.as_str(), &f.outcome))
            .collect();
        assert_eq!(ended, [(ID, &outcome)]);
        let endings = f.recorded.endings();
        assert_eq!(endings.len(), 1, "{endings:?}");
        assert_eq!(endings[0].id(), Some(ID));
        assert_eq!(
            matches!(endings[0], DownloadEvent::DownloadCancelled { .. }),
            end == End::Cancelled
        );
        assert!(f.manager.meters().is_empty());
    }
}
