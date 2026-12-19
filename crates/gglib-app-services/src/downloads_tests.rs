//! Tests for the download queue operations.

use std::sync::{Arc, Mutex};

use gglib_core::download::DownloadError;

use super::*;
use crate::error::GuiError;
use crate::test_support::{MockDownloadManager, listed_hub};

fn make_ops(mgr: MockDownloadManager) -> DownloadOps {
    DownloadOps::new(DownloadDeps {
        downloads: Arc::new(mgr),
        hf: Arc::new(listed_hub(&[
            "NousResearch/Hermes-3-Llama-3.1-8B-GGUF",
            "owner/plain-chat-GGUF",
        ])),
        gguf_parser: Arc::new(gglib_core::ports::NoopGgufParser),
        models_directory: None,
        core: None,
    })
}

/// Operations over a manager, and the calls that manager is sent.
fn recording_ops() -> (DownloadOps, Arc<Mutex<Vec<String>>>) {
    let mgr = MockDownloadManager::new();
    let calls = Arc::clone(&mgr.calls);
    (make_ops(mgr), calls)
}

#[tokio::test]
async fn get_queue_snapshot_returns_empty_snapshot() {
    let ops = make_ops(MockDownloadManager::new());
    let snapshot = ops.get_queue_snapshot().await;
    assert!(snapshot.is_idle() && snapshot.finished.is_empty());
}

/// The answer to a queue request is the ID the manager gave the download.
#[tokio::test]
async fn queue_download_answers_the_downloads_id() {
    let ops = make_ops(MockDownloadManager::new());
    let queued = ops.queue_download("mock/model".to_string(), None).await;
    assert_eq!(queued.unwrap().id, "mock/model:Q8_0");
}

#[tokio::test]
async fn cancel_download_succeeds_with_model_id_string() {
    // Ensure the parse-then-fallback path works when given a plain model ID
    let ops = make_ops(MockDownloadManager::new());
    let result = ops.cancel_download("some/model").await;
    assert!(result.is_ok());
}

/// Cancelling asks the manager to cancel that download, and nothing else:
/// a cancel must not drop an ended download's entry, as a removal does.
#[tokio::test]
async fn cancel_download_cancels_that_download() {
    let (ops, calls) = recording_ops();

    ops.cancel_download("owner/repo:Q8_0").await.unwrap();

    assert_eq!(*calls.lock().unwrap(), ["cancel_download owner/repo:Q8_0"]);
}

#[tokio::test]
async fn cancel_download_not_found_maps_to_gui_error() {
    let ops = make_ops(MockDownloadManager::failing_cancel());
    let result = ops.cancel_download("some/model").await;
    assert!(
        matches!(
            result,
            Err(GuiError::NotFound {
                entity: "download",
                ..
            })
        ),
        "expected GuiError::NotFound, got {result:?}"
    );
}

/// Removing asks the manager to take that download off the queue, which
/// also drops an ended download's entry; a cancel would leave it.
#[tokio::test]
async fn remove_from_queue_removes_that_download() {
    let (ops, calls) = recording_ops();

    ops.remove_from_queue("owner/repo:Q8_0").await.unwrap();

    assert_eq!(
        *calls.lock().unwrap(),
        ["remove_from_queue owner/repo:Q8_0"]
    );
}

#[tokio::test]
async fn reorder_queue_returns_new_position() {
    let mgr = MockDownloadManager {
        reorder_position: 3,
        ..MockDownloadManager::default()
    };
    let ops = make_ops(mgr);
    let result = ops.reorder_queue("some/model", 3).await;
    assert_eq!(result.unwrap(), 3);
}

#[tokio::test]
async fn cancel_all_completes_without_error() {
    let ops = make_ops(MockDownloadManager::new());
    // cancel_all is fire-and-forget (returns ())
    ops.cancel_all().await;
}

/// On the wire the answer to a queue request is the ID alone, under `id`:
/// the daemon writes this type and the CLI reads it.
#[test]
fn the_queue_answer_is_the_id_alone() {
    let answer = QueueDownloadResponse {
        id: "owner/repo:Q8_0".to_string(),
    };

    let json = serde_json::to_value(&answer).unwrap();

    assert_eq!(json, serde_json::json!({ "id": "owner/repo:Q8_0" }));
    let back: QueueDownloadResponse = serde_json::from_value(json).unwrap();
    assert_eq!(back, answer);
}

/// A repo looked up by its ID says whether it calls tools by core's guess
/// from its template and repo id. The mock Hub serves no template, so the
/// repo id decides.
#[tokio::test]
async fn a_hub_repo_calls_tools_by_cores_guess() {
    let ops = make_ops(MockDownloadManager::new());

    let hermes = ops
        .get_model_summary("NousResearch/Hermes-3-Llama-3.1-8B-GGUF")
        .await
        .unwrap();
    let plain = ops
        .get_model_summary("owner/plain-chat-GGUF")
        .await
        .unwrap();

    assert!(hermes.supports_tool_calls);
    assert!(!plain.supports_tool_calls);
}

/// A repository or label the resolver did not find is missing in the
/// resolver's own sentence, and a full queue is a conflict led by the
/// queueing: neither is an internal failure.
#[tokio::test]
async fn a_queue_the_resolver_finds_nothing_for_is_missing_and_a_full_queue_a_conflict() {
    let refusing = |refused| {
        make_ops(MockDownloadManager {
            queue_refusal: Some(refused),
            ..MockDownloadManager::default()
        })
    };
    let said = "owner/none is not a repository on Hugging Face";

    let missing = refusing(DownloadError::not_found(said))
        .queue_download("owner/none".to_owned(), None)
        .await;
    let full = refusing(DownloadError::queue_full(3))
        .queue_download("owner/repo".to_owned(), None)
        .await;

    assert!(
        matches!(&missing, Err(GuiError::Missing(message)) if message == said),
        "{missing:?}"
    );
    assert!(
        matches!(&full, Err(GuiError::Conflict(message))
            if message == "Could not queue the download: Queue full: maximum 3 downloads allowed"),
        "{full:?}"
    );
}
