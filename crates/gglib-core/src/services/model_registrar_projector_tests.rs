//! Tests for the projector a download brings: the link, and the file rows.

use std::path::Path;
use std::sync::Arc;

use super::*;
use crate::domain::{Model, ModelFileRole, NewModel};
use crate::paths::canonical_model_path;
use crate::ports::FirstBytesParser;
use crate::ports::ResolvedFile;
use crate::ports::huggingface::fake_hub::{FakeHub, stand_in_sha256};
use crate::services::memory_library_fixture::MemoryLibrary;

/// A finished download in `dir`: the weights `zeta.Q8_0.gguf`, whose name
/// sorts after the projector's, and `mmproj-F16.gguf` holding `projector`.
pub(super) fn downloaded(dir: &Path, projector: &str) -> CompletedDownload {
    let weights = dir.join("zeta.Q8_0.gguf");
    let projector_path = dir.join("mmproj-F16.gguf");
    std::fs::write(&weights, "weights").unwrap();
    std::fs::write(&projector_path, projector).unwrap();
    CompletedDownload {
        primary_path: weights.clone(),
        all_paths: vec![weights, projector_path.clone()],
        projector_path: Some(projector_path),
        components: vec![],
        variant_label: Some("Q8_0".to_owned()),
        repo_id: "owner/zeta-GGUF".to_owned(),
        commit_sha: "abc123".to_owned(),
        is_sharded: false,
        file_paths: None,
        hf_tags: vec![],
        hf_file_entries: vec![
            ResolvedFile::stand_in("zeta.Q8_0.gguf", 7),
            ResolvedFile::stand_in_projector("mmproj-F16.gguf", 9),
        ],
    }
}

pub(super) struct Registered {
    pub(super) answer: RegisteredDownload,
    pub(super) stored: Model,
    rows: Vec<(String, i32, Option<String>)>,
    roles: Vec<ModelFileRole>,
}

pub(super) async fn register(download: &CompletedDownload) -> Registered {
    register_into(Arc::default(), download, None).await
}

async fn register_into(
    library: Arc<MemoryLibrary>,
    download: &CompletedDownload,
    into: Option<i64>,
) -> Registered {
    let registrar =
        ModelRegistrar::new(library.clone(), Arc::new(FirstBytesParser), library.clone());
    let answer = registrar.register_model(download, into).await.unwrap();
    let records = library.records();
    Registered {
        answer,
        stored: library.models().remove(0),
        rows: records
            .iter()
            .map(|r| (r.file_path.clone(), r.file_index, Some(r.sha256.clone())))
            .collect(),
        roles: records.iter().map(|record| record.role).collect(),
    }
}

/// A library holding the model `download` is of, linked to `projector`,
/// with a record of each of `files` in its folder.
async fn holding(
    download: &CompletedDownload,
    projector: &Path,
    files: &[(&str, ModelFileRole)],
) -> Arc<MemoryLibrary> {
    let library = Arc::new(MemoryLibrary::default());
    let mut held = NewModel::new(
        "zeta".to_owned(),
        download.primary_path.clone(),
        Some(7.0),
        chrono::Utc::now(),
    );
    held.hf_repo_id = Some(download.repo_id.clone());
    held.variant_label = Some("Q8_0".to_owned());
    held.projector_path = Some(projector.to_path_buf());
    let records = ModelRecords {
        files: files
            .iter()
            .zip(0..)
            .map(|((path, role), index)| NewModelFile {
                file_index: index,
                file_path: (*path).to_owned(),
                role: *role,
                size: 1,
                sha256: "0".repeat(64),
            })
            .collect(),
        same_file_elsewhere: Vec::new(),
    };
    library.store(&held, None, Some(&records)).await.unwrap();
    library
}

/// The weights' record every model here has.
const WEIGHTS: (&str, ModelFileRole) = ("zeta.Q8_0.gguf", ModelFileRole::Weights);

fn both_rows() -> Vec<(String, i32, Option<String>)> {
    vec![
        (
            "zeta.Q8_0.gguf".to_owned(),
            0,
            Some(stand_in_sha256("zeta.Q8_0.gguf")),
        ),
        (
            "mmproj-F16.gguf".to_owned(),
            1,
            Some(stand_in_sha256("mmproj-F16.gguf")),
        ),
    ]
}

#[tokio::test]
async fn the_downloaded_projector_is_linked_and_the_weights_stay_primary() {
    let dir = tempfile::tempdir().unwrap();
    let download = downloaded(dir.path(), "projector");

    let registered = register(&download).await;

    let projector = canonical_model_path(&dir.path().join("mmproj-F16.gguf")).unwrap();
    assert_eq!(registered.answer.projector_refusal, None);
    assert_eq!(
        registered.answer.model.projector_path,
        Some(projector.clone())
    );
    assert_eq!(registered.stored.projector_path, Some(projector));
    assert_eq!(
        registered.stored.file_path,
        canonical_model_path(&download.primary_path).unwrap()
    );
    assert!(registered.stored.image_input());
}

/// The author's sampling recipe is looked for in the download's own
/// repository at the commit its files came from; a base repository no
/// download named a commit of is read at `main`.
#[tokio::test]
async fn the_generation_config_is_read_at_the_downloads_commit() {
    let dir = tempfile::tempdir().unwrap();
    let download = downloaded(dir.path(), "projector");
    let hub = Arc::new(FakeHub::default());
    let library = Arc::new(MemoryLibrary::default());
    let registrar = ModelRegistrar::new(library.clone(), Arc::new(FirstBytesParser), library)
        .with_hf_client(Arc::clone(&hub) as _);

    registrar.register_model(&download, None).await.unwrap();

    let asked = hub.generation_configs_asked.lock().unwrap().clone();
    assert_eq!(
        asked.first(),
        Some(&("owner/zeta-GGUF".to_owned(), "abc123".to_owned()))
    );
    assert!(
        asked[1..].iter().all(|(_, revision)| revision == "main"),
        "{asked:?}"
    );
}

#[tokio::test]
async fn every_file_of_the_group_gets_a_row_and_the_projector_is_last() {
    let dir = tempfile::tempdir().unwrap();

    let registered = register(&downloaded(dir.path(), "projector")).await;

    assert_eq!(registered.rows, both_rows());
    assert_eq!(
        registered.roles,
        [ModelFileRole::Weights, ModelFileRole::Projector]
    );
}

/// The file named as a projector holds weights: the model is in the library,
/// it is not linked, and the answer says why.
#[tokio::test]
async fn a_projector_whose_header_is_not_a_projector_leaves_the_model_unlinked() {
    let dir = tempfile::tempdir().unwrap();
    let download = downloaded(dir.path(), "weights");

    let registered = register(&download).await;

    assert_eq!(registered.stored.projector_path, None);
    assert_eq!(
        registered.stored.file_path,
        canonical_model_path(&download.primary_path).unwrap()
    );
    assert!(!registered.stored.image_input());
    let refusal = registered
        .answer
        .projector_refusal
        .expect("the refusal is reported");
    assert!(refusal.contains("mmproj-F16.gguf"), "{refusal}");
    assert!(refusal.contains("holds a model's weights"), "{refusal}");
    assert_eq!(registered.rows, both_rows(), "verification still covers it");
}

#[tokio::test]
async fn a_download_without_a_projector_is_registered_unlinked_and_reports_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut download = downloaded(dir.path(), "projector");
    download.projector_path = None;

    let registered = register(&download).await;

    assert_eq!(registered.stored.projector_path, None);
    assert_eq!(registered.answer.projector_refusal, None);
}

/// The model was linked by hand to a file no record of it names, and that
/// link is the one an update keeps.
#[tokio::test]
async fn a_projector_linked_by_hand_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let download = downloaded(dir.path(), "projector");
    let chosen = dir.path().join("elsewhere").join("mmproj-BF16.gguf");
    let library = holding(&download, &chosen, &[WEIGHTS]).await;

    let registered = register_into(library, &download, Some(1)).await;

    assert_eq!(registered.stored.projector_path, Some(chosen));
    let kept = registered
        .answer
        .projector_refusal
        .expect("the answer says the downloaded projector is not the link");
    assert!(kept.contains("keeps its link"), "{kept}");
    assert!(kept.contains("mmproj-BF16.gguf"), "{kept}");
    assert_eq!(registered.rows, both_rows());
}

/// The model is linked to the very projector the download brings again:
/// nothing changed, and nothing is reported.
#[tokio::test]
async fn a_model_linked_to_the_downloaded_projector_reports_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let download = downloaded(dir.path(), "projector");
    let linked = canonical_model_path(&dir.path().join("mmproj-F16.gguf")).unwrap();
    let projector = ("mmproj-F16.gguf", ModelFileRole::Projector);
    let library = holding(&download, &linked, &[WEIGHTS, projector]).await;

    let registered = register_into(library, &download, Some(1)).await;

    assert_eq!(registered.stored.projector_path, Some(linked));
    assert_eq!(registered.answer.projector_refusal, None);
}

/// The repository holds the projector an earlier download brought no more,
/// and this one brought its successor: the link moves to it.
#[tokio::test]
async fn a_downloaded_projector_gives_way_to_its_successor() {
    let dir = tempfile::tempdir().unwrap();
    let download = downloaded(dir.path(), "projector");
    let old = dir.path().join("mmproj-old.gguf");
    std::fs::write(&old, "projector").unwrap();
    let old = canonical_model_path(&old).unwrap();
    let projector = ("mmproj-old.gguf", ModelFileRole::Projector);
    let library = holding(&download, &old, &[WEIGHTS, projector]).await;

    let registered = register_into(library, &download, Some(1)).await;

    let successor = canonical_model_path(&dir.path().join("mmproj-F16.gguf")).unwrap();
    assert_eq!(registered.stored.projector_path, Some(successor));
    assert_eq!(registered.answer.projector_refusal, None);
    assert_eq!(registered.rows, both_rows());
}

/// The model's file is in a folder of its owner's, and the projector was
/// chosen by hand from another repository's folder, under the very name the
/// model's own record has: the link is the owner's, and an update keeps it.
#[tokio::test]
async fn a_hand_made_link_to_a_file_of_the_recorded_name_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let download = downloaded(dir.path(), "projector");
    let other = dir.path().join("owner_other-GGUF");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("mmproj-F16.gguf"), "projector").unwrap();
    let chosen = canonical_model_path(&other.join("mmproj-F16.gguf")).unwrap();
    let projector = ("mmproj-F16.gguf", ModelFileRole::Projector);
    let library = holding(&download, &chosen, &[WEIGHTS, projector]).await;

    let registered = register_into(library, &download, Some(1)).await;

    assert_eq!(registered.stored.projector_path, Some(chosen));
    let kept = registered
        .answer
        .projector_refusal
        .expect("the answer says the downloaded projector is not the link");
    assert!(kept.contains("keeps its link"), "{kept}");
}
