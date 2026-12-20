//! Tests for the update check of a model that has a projector.

use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use sha2::{Digest, Sha256};

use super::*;
use crate::domain::{Model, ModelFile, ModelFileRole, NewModel};
use crate::ports::ModelFilesRepositoryPort;
use crate::ports::huggingface::fake_hub::{FakeHub, hub_file};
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
    fixture_stored_as(dir, &label, store, hub)
}

/// The label `hub`'s repository gives the model's weights, as a download
/// stores it: the label of its variant whose files are `Q8_0`'s.
fn weights_label(hub: &FakeHub) -> String {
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

/// [`fixture_over`], for a model stored as `quantization`.
fn fixture_stored_as(
    dir: &Path,
    quantization: &str,
    store: Arc<dyn ModelFilesRepositoryPort>,
    hub: FakeHub,
) -> Fixture {
    let hub = Arc::new(hub);
    let service = ModelVerificationService::new(
        Arc::new(OneModelRepo(Mutex::new(model_in(dir, quantization)))),
        store,
        hub.clone(),
    );
    Fixture { service, hub }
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
    let f = fixture_stored_as(Path::new("/models/zeta"), "", Arc::new(Rows(rows)), hub);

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
