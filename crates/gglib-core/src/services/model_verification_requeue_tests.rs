//! Tests for the download a repair queues: the quantization it asks for,
//! what it answers, and what it says when the files are gone and nothing
//! fetches them.

use std::path::Path;
use std::sync::Arc;

use super::tests::{Fixture, REPO, Rows, WEIGHTS, fixture, fixture_queueing_on, row, sha256};
use crate::domain::ModelFile;
use crate::download::{DownloadError, DownloadId};
use crate::ports::AskedDownloads;
use crate::ports::huggingface::fake_hub::{FakeHub, hub_file};
use crate::services::{RepairStarted, missing_after_repair};

/// A repository holding [`WEIGHTS`], labelled `Q8_0`, beside `Q4_K_M`.
fn hub() -> FakeHub {
    FakeHub::repo(
        REPO,
        vec![
            hub_file(WEIGHTS, 7, "w-oid"),
            hub_file(SIBLING, 7, "q4-oid"),
        ],
    )
}

/// Another variant of [`REPO`], so its labels are the short ones.
const SIBLING: &str = "zeta.Q4_K_M.gguf";

/// A repository whose `Q8_0` variant is `shards`: what a download of it
/// fetches.
fn hub_with(shards: &[&str]) -> FakeHub {
    FakeHub::repo(
        REPO,
        shards
            .iter()
            .map(|shard| hub_file(shard, 7, "s-oid"))
            .chain([hub_file(SIBLING, 7, "q4-oid")])
            .collect(),
    )
}

/// [`WEIGHTS`] in `dir` with bytes its row does not match, and that row.
fn corrupt_weights(dir: &Path) -> Vec<ModelFile> {
    std::fs::write(dir.join(WEIGHTS), "damaged").unwrap();
    vec![row(0, WEIGHTS, &sha256("weights"))]
}

/// A model stored as `quantization` with corrupt weights in `dir`, whose
/// repair queues on `queued`.
fn stored_as(dir: &Path, quantization: &str, queued: AskedDownloads) -> Fixture {
    let rows = Arc::new(Rows(corrupt_weights(dir)));
    fixture_queueing_on(dir, quantization, rows, hub(), queued)
}

// ── The label asked for ──────────────────────────────────────────────────

/// The queue is asked for the model's variant by the label the repository
/// gives it now. The repository is asked for once.
#[tokio::test]
async fn a_repair_asks_for_the_variant_the_model_is_of() {
    for stored in ["Q8_0", "q8_0"] {
        let dir = tempfile::tempdir().unwrap();
        let f = stored_as(dir.path(), stored, AskedDownloads::default());

        let started = f.service.repair_model(1, None).await.unwrap();

        assert_eq!(
            f.hub.snapshots_of(REPO),
            1,
            "the Hub, for a model stored as {stored}"
        );
        assert_eq!(
            f.queued.asked(),
            [(REPO.to_owned(), Some("Q8_0".to_owned()))],
            "the queue, for a model stored as {stored}"
        );
        assert_eq!(started.id, format!("{REPO}:Q8_0"));
    }
}

/// A model stored with no label names no variant to fetch: it is refused
/// before the Hub is asked, while the file is still there.
#[tokio::test]
async fn a_model_stored_without_a_label_is_refused_before_anything_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let f = stored_as(dir.path(), "", AskedDownloads::default());

    let refused = f.service.repair_model(1, None).await.unwrap_err();

    assert_eq!(
        refused,
        "Model does not have HuggingFace repository information"
    );
    assert_eq!(f.hub.snapshots_of(REPO), 0, "the Hub is not asked");
    assert!(dir.path().join(WEIGHTS).exists(), "nothing is deleted");
    assert!(f.queued.asked().is_empty(), "nothing is queued");
}

/// A model whose file and label the repository has no more is refused, by
/// name, while the file is still there: no other variant stands in for it.
#[tokio::test]
async fn a_label_the_repository_has_no_variant_of_is_refused_before_anything_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let rows = Arc::new(Rows(corrupt_weights(dir.path())));
    let hub = FakeHub::repo(REPO, vec![hub_file(SIBLING, 7, "q4-oid")]);
    let f = fixture_queueing_on(dir.path(), "Q6_K", rows, hub, AskedDownloads::default());

    let refused = f.service.repair_model(1, None).await.unwrap_err();

    assert_eq!(
        refused,
        format!(
            "No variant of {REPO} is labelled 'Q6_K' any more, so this model's files cannot \
             be found there. The files on disk are as they were"
        )
    );
    assert!(dir.path().join(WEIGHTS).exists(), "nothing is deleted");
    assert!(f.queued.asked().is_empty(), "nothing is queued");
}

/// A stored label is compared with the repository's labels as it is, never
/// read as a request: a label another variant holds as a token
/// (`UD-Q8_0`) does not stand in for it, and nothing is deleted.
#[tokio::test]
async fn a_label_only_another_variant_holds_as_a_token_is_refused_before_anything_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let rows = Arc::new(Rows(corrupt_weights(dir.path())));
    let hub = FakeHub::repo(
        REPO,
        vec![
            hub_file("zeta.UD-Q8_0.gguf", 7, "ud-oid"),
            hub_file(SIBLING, 7, "q4-oid"),
        ],
    );
    let f = fixture_queueing_on(dir.path(), "Q8_0", rows, hub, AskedDownloads::default());

    let refused = f.service.repair_model(1, None).await.unwrap_err();

    assert!(
        refused.starts_with(&format!("No variant of {REPO} is labelled 'Q8_0' any more")),
        "{refused}"
    );
    assert!(dir.path().join(WEIGHTS).exists(), "nothing is deleted");
    assert!(f.queued.asked().is_empty(), "nothing is queued");
}

// ── What a repair answers ────────────────────────────────────────────────

/// Three shards: one corrupt, one missing, one healthy. The answer names the
/// download and the two it is to bring back, and the healthy one stays.
#[tokio::test]
async fn a_repair_answers_its_download_and_the_files_it_fetches_again() {
    let (corrupt, missing, healthy) = (
        "zeta.Q8_0-00001-of-00003.gguf",
        "zeta.Q8_0-00002-of-00003.gguf",
        "zeta.Q8_0-00003-of-00003.gguf",
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(corrupt), "damaged").unwrap();
    std::fs::write(dir.path().join(healthy), "weights").unwrap();
    let rows = vec![
        row(0, corrupt, &sha256("weights")),
        row(1, missing, &sha256("weights")),
        row(2, healthy, &sha256("weights")),
    ];
    let f = fixture(dir.path(), rows, hub_with(&[corrupt, missing, healthy]));

    let started = f.service.repair_model(1, None).await.unwrap();

    assert_eq!(
        started,
        RepairStarted {
            id: "owner/zeta-GGUF:Q8_0".to_owned(),
            files: vec![corrupt.to_owned(), missing.to_owned()],
        }
    );
    assert!(!dir.path().join(corrupt).exists(), "the corrupt file goes");
    assert!(dir.path().join(healthy).exists(), "the healthy one stays");
    assert_eq!(f.queued.asked().len(), 1, "one download for both");
}

// ── When nothing fetches the files ───────────────────────────────────────

/// The Hub is asked what the download fetches before any file is deleted, so
/// a repository that no longer holds the model's files costs it nothing.
#[tokio::test]
async fn a_repository_without_the_files_stops_a_repair_before_anything_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let rows = corrupt_weights(dir.path());
    let f = fixture(dir.path(), rows, FakeHub::repo(REPO, Vec::new()));

    let failed = f.service.repair_model(1, None).await.unwrap_err();

    assert!(
        failed.starts_with("No variant of owner/zeta-GGUF is labelled 'Q8_0' any more"),
        "{failed}"
    );
    assert!(dir.path().join(WEIGHTS).exists(), "nothing is deleted");
    assert!(f.queued.asked().is_empty(), "nothing is queued");
}

/// The queue refuses once the file is gone. The repair fails, and says which
/// file is missing and the command that fetches it.
#[tokio::test]
async fn a_queue_that_refuses_after_the_delete_names_the_missing_files_and_what_fetches_them() {
    let dir = tempfile::tempdir().unwrap();
    let full = AskedDownloads::refusing(DownloadError::queue_full(10));
    let f = stored_as(dir.path(), "Q8_0", full);

    let failed = f.service.repair_model(1, None).await.unwrap_err();

    assert_eq!(
        failed,
        "The download that fetches them again could not be queued: Queue full: maximum 10 \
         downloads allowed. Missing from the model's folder: zeta.Q8_0.gguf. Run `gglib model \
         download owner/zeta-GGUF --quantization Q8_0` to fetch what is missing."
    );
    assert!(!dir.path().join(WEIGHTS).exists(), "as the message says");
    assert_eq!(f.queued.asked().len(), 1, "it was asked once");
}

/// A directory where a shard should be cannot be deleted as a file. It is
/// not fetched again, so it is not named, and the shard that could be
/// deleted is.
#[tokio::test]
async fn a_file_that_cannot_be_deleted_is_not_among_those_fetched_again() {
    let (stuck, corrupt) = (
        "zeta.Q8_0-00001-of-00002.gguf",
        "zeta.Q8_0-00002-of-00002.gguf",
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(stuck)).unwrap();
    std::fs::write(dir.path().join(corrupt), "damaged").unwrap();
    let rows = vec![
        row(0, stuck, &sha256("weights")),
        row(1, corrupt, &sha256("weights")),
    ];
    let f = fixture(dir.path(), rows, hub_with(&[stuck, corrupt]));

    let started = f.service.repair_model(1, None).await.unwrap();

    assert_eq!(started.files, [corrupt]);
    assert!(dir.path().join(stuck).exists());
}

/// When none of the unhealthy files can be deleted, a download would fetch
/// nothing: the repair fails and queues none.
#[tokio::test]
async fn a_repair_that_could_delete_nothing_queues_nothing() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(WEIGHTS)).unwrap();
    let rows = vec![row(0, WEIGHTS, &sha256("weights"))];
    let f = fixture(dir.path(), rows, hub());

    let failed = f.service.repair_model(1, None).await.unwrap_err();

    assert_eq!(
        failed,
        "No unhealthy file could be deleted, so nothing was queued"
    );
    assert!(f.queued.asked().is_empty());
}

// ── The words for files that did not come back ───────────────────────────

#[test]
fn the_missing_files_are_named_with_the_command_that_fetches_them() {
    let files = ["a.gguf".to_owned(), "b.gguf".to_owned()];

    assert_eq!(
        missing_after_repair(&DownloadId::new("owner/repo", Some("UD-Q6_K")), &files),
        "Missing from the model's folder: a.gguf, b.gguf. Run `gglib model download owner/repo \
         --quantization UD-Q6_K` to fetch what is missing."
    );
    assert_eq!(
        missing_after_repair(&DownloadId::from("owner/repo"), &files[..1]),
        "Missing from the model's folder: a.gguf. Run `gglib model download owner/repo` to \
         fetch what is missing."
    );
}
