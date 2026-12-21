//! Tests for the update check and repair of a model that has a projector.

use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use sha2::{Digest, Sha256};

use super::*;
use crate::domain::{Model, ModelFileRole, NewModel, NewModelFile, SameFile};
use crate::ports::huggingface::fake_hub::{FakeHub, hub_file, undigested_file};
use crate::ports::{AskedDownloads, FirstBytesParser, ModelFilesRepositoryPort};
use crate::ports::{HfPortError, RepositoryError};
use crate::services::model_projector::tests::OneModelRepo;
use crate::services::{FileChange, FileChangeKind, UpdateCheckError};

pub(super) const REPO: &str = "owner/zeta-GGUF";
pub(super) const WEIGHTS: &str = "zeta.Q8_0.gguf";
pub(super) const PROJECTOR: &str = "mmproj-F16.gguf";

/// Answers the rows it was made with.
pub(crate) struct Rows(pub(crate) Vec<ModelFile>);

#[async_trait]
impl ModelFilesRepositoryPort for Rows {
    async fn record(
        &self,
        _model_id: i64,
        _files: &[NewModelFile],
        _same_file_elsewhere: &[SameFile],
    ) -> Result<(), RepositoryError> {
        unimplemented!("the rows are the ones it was made with")
    }
    async fn get_by_model_id(&self, _model_id: i64) -> Result<Vec<ModelFile>, RepositoryError> {
        Ok(self.0.clone())
    }
}

pub(super) fn sha256(content: &str) -> String {
    format!("{:x}", Sha256::digest(content.as_bytes()))
}

/// The record of file `name`, at `index`, with `oid` as its SHA-256: a
/// projector when it is named as one, weights otherwise.
pub(super) fn row(index: i32, name: &str, oid: &str) -> ModelFile {
    ModelFile {
        model_id: 1,
        file_index: index,
        file_path: name.to_owned(),
        role: if name.contains("mmproj") {
            ModelFileRole::Projector
        } else {
            ModelFileRole::Weights
        },
        size: 1,
        sha256: oid.to_owned(),
    }
}

/// Model 1, a download of [`REPO`]'s [`WEIGHTS`] stored with the variant
/// label `quantization`, or none when it is empty, whose weights are in
/// `dir` and which links [`PROJECTOR`] there, as the download that fetched
/// it did.
fn model_in(dir: &Path, quantization: &str) -> Model {
    let mut new = NewModel::new("zeta".to_owned(), dir.join(WEIGHTS), Some(7.0), Utc::now());
    new.hf_repo_id = Some(REPO.to_owned());
    new.variant_label = (!quantization.is_empty()).then(|| quantization.to_owned());
    new.projector_path = Some(dir.join(PROJECTOR));
    Model::stored(1, &new)
}

pub(super) struct Fixture {
    pub service: ModelVerificationService,
    pub hub: Arc<FakeHub>,
    pub queued: Arc<AskedDownloads>,
}

pub(super) fn fixture(dir: &Path, rows: Vec<ModelFile>, hub: FakeHub) -> Fixture {
    fixture_over(dir, Arc::new(Rows(rows)), hub)
}

/// [`fixture`] over a store of the caller's.
pub(super) fn fixture_over(
    dir: &Path,
    store: Arc<dyn ModelFilesRepositoryPort>,
    hub: FakeHub,
) -> Fixture {
    let label = weights_label(&hub);
    fixture_queueing_on(dir, &label, store, hub, AskedDownloads::default())
}

/// The label `hub`'s repository gives the model's weights, as a download
/// stores it: the label of its variant whose files are `Q8_0`'s.
pub(super) fn weights_label(hub: &FakeHub) -> String {
    hub.repos
        .first()
        .and_then(|repo| {
            repo.variants().into_iter().find(|variant| {
                let first = &variant.file_paths[0];
                first.contains("Q8_0") && !first.contains("mmproj")
            })
        })
        .map_or_else(|| "Q8_0".to_owned(), |variant| variant.label)
}

/// [`fixture_over`], for a model stored as `quantization` whose repair
/// queues on `queued`.
pub(super) fn fixture_queueing_on(
    dir: &Path,
    quantization: &str,
    store: Arc<dyn ModelFilesRepositoryPort>,
    hub: FakeHub,
    queued: AskedDownloads,
) -> Fixture {
    let hub = Arc::new(hub);
    let queued = Arc::new(queued);
    let service = ModelVerificationService::new(
        Arc::new(OneModelRepo(Mutex::new(model_in(dir, quantization)))),
        store,
        hub.clone(),
        queued.clone(),
        Arc::new(FirstBytesParser),
    );
    Fixture {
        service,
        hub,
        queued,
    }
}

// ── The update check ─────────────────────────────────────────────────────

/// A projector whose SHA-256 on the Hub is not the one stored is one
/// changed file, read from one request for the repository.
#[tokio::test]
async fn the_update_check_reports_a_changed_projector_from_one_request() {
    let rows = vec![row(0, WEIGHTS, "w-oid"), row(1, PROJECTOR, "p-old")];
    let hub = FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 1, "w-oid")])
        .with_projector(REPO, hub_file("mmproj-BF16.gguf", 1, "other"))
        .with_projector(REPO, hub_file(PROJECTOR, 1, "p-new"));
    let f = fixture(Path::new("/models/zeta"), rows, hub);

    let check = f.service.check_for_updates(1).await.unwrap();

    assert!(!check.up_to_date);
    assert_eq!(
        check.changes,
        [FileChange {
            path: PROJECTOR.to_owned(),
            change: FileChangeKind::Changed,
        }]
    );
    assert_eq!(check.line, "1 file changed");
    assert_eq!(f.hub.snapshots_of(REPO), 1);
}

#[tokio::test]
async fn an_unchanged_model_is_up_to_date_from_one_request() {
    let rows = vec![row(0, WEIGHTS, "w-oid"), row(1, PROJECTOR, "p-oid")];
    let hub = FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 1, "w-oid")])
        .with_projector(REPO, hub_file(PROJECTOR, 1, "p-oid"));
    let f = fixture(Path::new("/models/zeta"), rows, hub);

    let check = f.service.check_for_updates(1).await.unwrap();

    assert!(check.up_to_date);
    assert_eq!(check.line, "Up to date");
    assert_eq!(f.hub.snapshots_of(REPO), 1);
}

/// A model stored with no label names no variant on the Hub: there is
/// nothing to compare, and the Hub is not asked.
#[tokio::test]
async fn a_model_with_no_label_is_not_from_the_hub_and_the_hub_is_not_asked() {
    let rows = vec![row(0, WEIGHTS, "w-oid")];
    let hub = FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 1, "w-oid")]);
    let f = fixture_queueing_on(
        Path::new("/models/zeta"),
        "",
        Arc::new(Rows(rows)),
        hub,
        AskedDownloads::default(),
    );

    let refused = f.service.check_for_updates(1).await.unwrap_err();

    assert!(
        matches!(&refused, UpdateCheckError::NotFromHub { name } if name == "zeta"),
        "{refused:?}"
    );
    assert_eq!(f.hub.snapshots_of(REPO), 0);
}

/// The Hub's rate limit, and a Hub that cannot be reached, are the Hub's
/// own errors, kept as they are.
#[tokio::test]
async fn the_hubs_rate_limit_and_an_unreachable_hub_are_its_own_errors() {
    let rows = || vec![row(0, WEIGHTS, "w-oid")];
    let limited = fixture(
        Path::new("/models/zeta"),
        rows(),
        FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 1, "w-oid")]).api_limited(),
    );
    let unreachable = fixture(
        Path::new("/models/zeta"),
        rows(),
        FakeHub {
            refusal: Some(|| HfPortError::Network {
                message: "no route to host".to_owned(),
            }),
            ..FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 1, "w-oid")])
        },
    );

    let limit = limited.service.check_for_updates(1).await.unwrap_err();
    let down = unreachable.service.check_for_updates(1).await.unwrap_err();

    assert!(
        matches!(
            &limit,
            UpdateCheckError::Hub(HfPortError::RateLimited { .. })
        ),
        "{limit:?}"
    );
    assert_eq!(
        down.to_string(),
        "Could not ask Hugging Face: Network error: no route to host"
    );
}

/// A model downloaded without a projector has no row for one, and the
/// repository's projector is not compared.
#[tokio::test]
async fn a_model_without_a_projector_row_checks_its_weights_alone() {
    let rows = vec![row(0, WEIGHTS, "w-old")];
    let hub = FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 1, "w-new")])
        .with_projector(REPO, hub_file(PROJECTOR, 1, "p-new"));
    let f = fixture(Path::new("/models/zeta"), rows, hub);

    let check = f.service.check_for_updates(1).await.unwrap();

    assert_eq!(check.line, "1 file changed");
    assert_eq!(check.changes[0].path, WEIGHTS);
    assert_eq!(f.hub.snapshots_of(REPO), 1);
}

// ── Repair ───────────────────────────────────────────────────────────────

/// A directory holding healthy weights and a projector whose bytes no longer
/// match its row, though its header still says what it is, and the rows for
/// both.
fn corrupt_projector_on_disk(dir: &Path) -> Vec<ModelFile> {
    std::fs::write(dir.join(WEIGHTS), "weights").unwrap();
    std::fs::write(dir.join(PROJECTOR), "projector, damaged").unwrap();
    vec![
        row(0, WEIGHTS, &sha256("weights")),
        row(1, PROJECTOR, &sha256("projector")),
    ]
}

#[tokio::test]
async fn a_corrupt_projector_is_deleted_and_its_group_is_queued_again() {
    let dir = tempfile::tempdir().unwrap();
    let rows = corrupt_projector_on_disk(dir.path());
    let hub = FakeHub::repo(
        REPO,
        vec![
            hub_file(WEIGHTS, 7, "w-oid"),
            hub_file("zeta.Q4_K_M.gguf", 7, "q4"),
        ],
    )
    .with_projector(REPO, hub_file(PROJECTOR, 9, "p-oid"));
    let f = fixture(dir.path(), rows, hub);

    let started = f.service.repair_model(1, None).await.unwrap();

    assert_eq!(started.id, "owner/zeta-GGUF:Q8_0");
    assert_eq!(started.files, [PROJECTOR]);
    assert!(
        !dir.path().join(PROJECTOR).exists(),
        "the corrupt file goes"
    );
    assert!(dir.path().join(WEIGHTS).exists(), "healthy weights stay");
    assert_eq!(
        f.queued.asked(),
        [(REPO.to_owned(), Some("Q8_0".to_owned()))]
    );
    // What was queued is a group that holds the projector.
    let group = download_group(f.hub.as_ref(), &FirstBytesParser, &f.hub.repos[0], "Q8_0")
        .await
        .unwrap();
    assert!(group.files().any(|file| file.path == PROJECTOR));
}

/// The repository no longer has the projector the model was downloaded with:
/// a download would not bring it back, so it is not deleted.
#[tokio::test]
async fn a_corrupt_projector_no_download_fetches_is_left_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let rows = corrupt_projector_on_disk(dir.path());
    let hub = FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 7, "w-oid")])
        .with_projector(REPO, hub_file("mmproj-BF16.gguf", 9, "other"));
    let f = fixture(dir.path(), rows, hub);

    let refused = f.service.repair_model(1, None).await.unwrap_err();

    assert!(refused.contains(PROJECTOR), "{refused}");
    assert!(refused.contains("--projector"), "{refused}");
    assert!(dir.path().join(PROJECTOR).exists(), "nothing is deleted");
    assert!(f.queued.asked().is_empty(), "nothing is queued");
}

/// The Hub gives no SHA-256 for the projector a download would fetch, so
/// that download would be refused: the repair is refused first, with every
/// file still in place.
#[tokio::test]
async fn a_repair_whose_download_would_be_refused_deletes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let rows = corrupt_projector_on_disk(dir.path());
    let hub = FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 7, "w-oid")])
        .with_projector(REPO, undigested_file(PROJECTOR, 9));
    let f = fixture(dir.path(), rows, hub);

    let refused = f.service.repair_model(1, None).await.unwrap_err();

    assert_eq!(
        refused,
        format!(
            "{PROJECTOR} in {REPO} has no SHA-256 on Hugging Face, so its bytes could not be \
             checked. It is not downloaded."
        )
    );
    assert!(dir.path().join(PROJECTOR).exists(), "nothing is deleted");
    assert!(f.queued.asked().is_empty(), "nothing is queued");
}

/// The same for weights the Hub gives no SHA-256 for, beside a healthy
/// projector.
#[tokio::test]
async fn corrupt_weights_with_no_sha256_on_the_hub_are_left_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let rows = corrupt_projector_on_disk(dir.path());
    std::fs::write(dir.path().join(PROJECTOR), "projector").unwrap();
    std::fs::write(dir.path().join(WEIGHTS), "damaged").unwrap();
    let hub = FakeHub::repo(REPO, vec![undigested_file(WEIGHTS, 7)])
        .with_projector(REPO, hub_file(PROJECTOR, 9, "p-oid"));
    let f = fixture(dir.path(), rows, hub);

    let refused = f.service.repair_model(1, None).await.unwrap_err();

    assert!(
        refused.starts_with(&format!("{WEIGHTS} in {REPO} has no SHA-256")),
        "{refused}"
    );
    assert!(dir.path().join(WEIGHTS).exists(), "nothing is deleted");
    assert!(f.queued.asked().is_empty(), "nothing is queued");
}

/// The same projector beside corrupt weights: the weights are repaired, and
/// the projector the download would not bring back still stays.
#[tokio::test]
async fn corrupt_weights_are_repaired_around_a_projector_that_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let rows = corrupt_projector_on_disk(dir.path());
    std::fs::write(dir.path().join(WEIGHTS), "damaged").unwrap();
    let hub = FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 7, "w-oid")]);
    let f = fixture(dir.path(), rows, hub);

    f.service.repair_model(1, None).await.unwrap();

    assert!(!dir.path().join(WEIGHTS).exists());
    assert!(dir.path().join(PROJECTOR).exists());
    assert_eq!(f.queued.asked().len(), 1);
}

/// Repair by index, as the update flow asks it: the projector's row index.
#[tokio::test]
async fn a_projector_named_by_its_index_is_repaired() {
    let dir = tempfile::tempdir().unwrap();
    let rows = corrupt_projector_on_disk(dir.path());
    let hub = FakeHub::repo(REPO, vec![hub_file(WEIGHTS, 7, "w-oid")])
        .with_projector(REPO, hub_file(PROJECTOR, 9, "p-new"));
    let f = fixture(dir.path(), rows, hub);

    f.service.repair_model(1, Some(vec![1])).await.unwrap();

    assert!(!dir.path().join(PROJECTOR).exists());
    assert!(dir.path().join(WEIGHTS).exists());
    assert_eq!(f.queued.asked().len(), 1);
}
