//! Tests that verify reads a model's files where its download wrote them,
//! when its weights sit in a repository subdirectory, that each file is named
//! by what it is, and that a model is verified once at a time.

use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::Utc;

use super::tests::{REPO, Rows, row, sha256};
use crate::domain::{ComponentRole, ModelFileRole};
use crate::domain::{Model, ModelFile, NewModel};
use crate::ports::huggingface::fake_hub::{FakeHub, hub_file};
use crate::services::model_projector::tests::OneModelRepo;
use crate::services::{
    ModelVerificationService, OverallHealth, ShardHealth, ShardProgress, VerifiedFileKind,
};

const FIRST: &str = "BF16/zeta-BF16-00001-of-00002.gguf";
const SECOND: &str = "BF16/zeta-BF16-00002-of-00002.gguf";
const PROJECTOR: &str = "mmproj-BF16.gguf";

/// A `BF16` download of [`REPO`] into `dir`, as a download writes it: the
/// two shards under `BF16/`, the projector at the root. Each shard holds its
/// own name, the projector a projector's header, and each row holds its
/// content's hash.
fn downloaded_into(dir: &Path) -> Vec<ModelFile> {
    std::fs::create_dir_all(dir.join("BF16")).unwrap();
    [(FIRST, FIRST), (SECOND, SECOND), (PROJECTOR, "projector")]
        .into_iter()
        .zip(0..)
        .map(|((name, content), index)| {
            std::fs::write(dir.join(name), content).unwrap();
            row(index, name, &sha256(content))
        })
        .collect()
}

/// The service for model 1, whose file is the first shard in `dir`, over
/// `rows`.
fn service(dir: &Path, rows: Vec<ModelFile>) -> ModelVerificationService {
    let mut new = NewModel::new("zeta".to_owned(), dir.join(FIRST), Some(27.0), Utc::now());
    new.hf_repo_id = Some(REPO.to_owned());
    new.variant_label = Some("BF16".to_owned());
    let hub = FakeHub::repo(
        REPO,
        vec![
            hub_file(FIRST, 1, "a"),
            hub_file(SECOND, 1, "b"),
            hub_file("Q8_0/zeta-Q8_0.gguf", 1, "c"),
        ],
    )
    .with_projector(REPO, hub_file(PROJECTOR, 1, "p"));
    ModelVerificationService::new(
        Arc::new(OneModelRepo(Mutex::new(Model::stored(1, &new)))),
        Arc::new(Rows(rows)),
        Arc::new(hub),
    )
}

#[tokio::test]
async fn shards_in_a_subdirectory_and_a_projector_at_the_root_are_healthy() {
    let dir = tempfile::tempdir().unwrap();
    let rows = downloaded_into(dir.path());
    let service = service(dir.path(), rows);

    let (mut progress, handle) = service.verify_model_integrity(1).await.unwrap();
    let mut started = Vec::new();
    while let Some(update) = progress.recv().await {
        if matches!(update.shard_progress, ShardProgress::Starting) {
            started.push(update.kind.label());
        }
    }
    let report = handle.await.unwrap().unwrap();

    assert_eq!(report.overall_health, OverallHealth::Healthy);
    let files: Vec<_> = report
        .shards
        .iter()
        .map(|file| (file.index, file.kind, file.file_path.as_str(), &file.health))
        .collect();
    assert_eq!(
        files,
        [
            (
                0,
                VerifiedFileKind::Shard { number: 1, of: 2 },
                FIRST,
                &ShardHealth::Healthy
            ),
            (
                1,
                VerifiedFileKind::Shard { number: 2, of: 2 },
                SECOND,
                &ShardHealth::Healthy
            ),
            (
                2,
                VerifiedFileKind::Projector,
                PROJECTOR,
                &ShardHealth::Healthy
            ),
        ]
    );
    assert_eq!(started, ["Shard 1/2", "Shard 2/2", "Projector"]);
}

/// A model is being verified until its last file is read. Nobody takes the
/// progress here, so the verification stands in the middle of its files:
/// another is refused then, and not once it is over.
#[tokio::test]
async fn a_model_is_being_verified_until_its_last_file_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let gone = (0..200).map(|index| row(index, &format!("{index}.gguf"), "a"));
    let service = service(dir.path(), gone.collect());

    let (mut progress, handle) = service.verify_model_integrity(1).await.unwrap();
    while progress.len() < progress.max_capacity() {
        tokio::task::yield_now().await;
    }
    let refused = service.verify_model_integrity(1).await.map(|_| ());
    assert_eq!(refused, Err("Model 1 is already being verified".to_owned()));

    while progress.recv().await.is_some() {}
    handle.await.unwrap().unwrap();
    assert!(service.verify_model_integrity(1).await.is_ok());
}

#[test]
fn a_projector_and_a_companion_are_no_shards_and_shards_count_from_one() {
    // A companion's record holds its full path, on whichever OS runs this.
    let elsewhere = std::env::temp_dir().join("other").join("vae.gguf");
    let mut companion = row(2, elsewhere.to_str().unwrap(), "c");
    companion.role = ModelFileRole::Component(ComponentRole::Vae);
    let rows = [
        row(0, "zeta.Q8_0.gguf", "w"),
        row(1, "mmproj-F16.gguf", "p"),
        companion,
    ];

    let kinds = VerifiedFileKind::of_rows(&rows);

    assert_eq!(
        kinds,
        [
            VerifiedFileKind::Shard { number: 1, of: 1 },
            VerifiedFileKind::Projector,
            VerifiedFileKind::Companion,
        ]
    );
    let labels: Vec<String> = kinds.into_iter().map(VerifiedFileKind::label).collect();
    assert_eq!(labels, ["Shard 1/1", "Projector", "Companion"]);
}
