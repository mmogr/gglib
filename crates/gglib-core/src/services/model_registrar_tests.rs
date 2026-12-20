//! A registration with nothing to link: the row it makes, and other models'
//! records of the files it brought.

use std::path::PathBuf;

use super::*;
use crate::domain::{ComponentRole, ModelComponent, ModelFile, NewModel};
use crate::ports::{NoopGgufParser, ResolvedFile};
use crate::services::memory_library_fixture::MemoryLibrary;

/// A registrar over `library` that reads no header.
fn registrar(library: &Arc<MemoryLibrary>) -> ModelRegistrar {
    ModelRegistrar::new(library.clone(), Arc::new(NoopGgufParser), library.clone())
}

/// A finished download of `files`, each a path on disk and the file there.
fn download(label: &str, files: Vec<(PathBuf, ResolvedFile)>) -> CompletedDownload {
    let (all_paths, hf_file_entries): (Vec<_>, Vec<_>) = files.into_iter().unzip();
    CompletedDownload {
        primary_path: all_paths[0].clone(),
        all_paths,
        projector_path: None,
        components: vec![],
        variant_label: Some(label.to_owned()),
        repo_id: "owner/a-GGUF".to_owned(),
        commit_sha: "1".repeat(40),
        is_sharded: false,
        file_paths: None,
        hf_tags: vec![],
        hf_file_entries,
    }
}

/// `library` holding model `name` at `path`, its records `files`.
async fn holding(library: &MemoryLibrary, name: &str, path: PathBuf, files: Vec<NewModelFile>) {
    let mut model = NewModel::new(name.to_owned(), path, None, Utc::now());
    model.components = files
        .iter()
        .filter_map(|file| match file.role {
            ModelFileRole::Component(role) => Some(ModelComponent {
                role,
                path: PathBuf::from(&file.file_path),
            }),
            _ => None,
        })
        .collect();
    let records = ModelRecords {
        files,
        same_file_elsewhere: Vec::new(),
    };
    library.store(&model, None, Some(&records)).await.unwrap();
}

/// A record of `path` with a digest no file has.
fn stale(index: i32, path: &str, role: ModelFileRole) -> NewModelFile {
    NewModelFile {
        file_index: index,
        file_path: path.to_owned(),
        role,
        size: 1,
        sha256: "0".repeat(64),
    }
}

/// `library`'s record of `path` for model `model_id`.
fn record_of(library: &MemoryLibrary, model_id: i64, path: &str) -> Option<ModelFile> {
    library
        .records()
        .into_iter()
        .find(|record| record.model_id == model_id && record.file_path == path)
}

/// Two variants of one repository share its projector. The second's
/// download records the projector with its size and SHA-256, and the first
/// model's record of the same file on disk is given them too.
#[tokio::test]
async fn a_file_another_model_records_takes_the_size_and_sha256_just_verified() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.Q4_K_M.gguf", "a.Q8_0.gguf", "mmproj.gguf"] {
        std::fs::write(dir.path().join(name), name).unwrap();
    }
    let library = Arc::new(MemoryLibrary::default());
    holding(
        &library,
        "a",
        dir.path().join("a.Q4_K_M.gguf"),
        vec![
            stale(0, "a.Q4_K_M.gguf", ModelFileRole::Weights),
            stale(1, "mmproj.gguf", ModelFileRole::Projector),
        ],
    )
    .await;
    let projector = ResolvedFile::stand_in_projector("mmproj.gguf", 300);
    let verified = (300, projector.sha256.clone());

    let second = registrar(&library)
        .register_model(
            &download(
                "Q8_0",
                vec![
                    (
                        dir.path().join("a.Q8_0.gguf"),
                        ResolvedFile::stand_in("a.Q8_0.gguf", 7),
                    ),
                    (dir.path().join("mmproj.gguf"), projector),
                ],
            ),
            None,
        )
        .await
        .unwrap()
        .model;

    assert_eq!(second.id, 2);
    for model in [1, 2] {
        let record = record_of(&library, model, "mmproj.gguf").unwrap();
        assert_eq!((record.size, record.sha256), verified.clone(), "{model}");
    }
    let untouched = record_of(&library, 1, "a.Q4_K_M.gguf").unwrap();
    assert_eq!(untouched.sha256, "0".repeat(64));
}

/// A companion the new model is not linked to gets no record of its own,
/// and another model's record of that file on disk still takes the size and
/// SHA-256 the download just verified.
#[tokio::test]
async fn an_unlinked_companion_still_updates_another_models_record() {
    let dir = tempfile::tempdir().unwrap();
    let vae = dir.path().join("ae.safetensors");
    for path in [
        dir.path().join("a.gguf"),
        dir.path().join("b.gguf"),
        vae.clone(),
    ] {
        std::fs::write(&path, b"x").unwrap();
    }
    let vae_record = resolved_or_literal(&vae).to_string_lossy().into_owned();
    let library = Arc::new(MemoryLibrary::default());
    holding(
        &library,
        "a",
        dir.path().join("a.gguf"),
        vec![
            stale(0, "a.gguf", ModelFileRole::Weights),
            stale(1, &vae_record, ModelFileRole::Component(ComponentRole::Vae)),
        ],
    )
    .await;
    let companion =
        ResolvedFile::stand_in_companion(ComponentRole::Vae, "owner/vae", "ae.safetensors", 300);

    registrar(&library)
        .register_model(
            &download(
                "Q8_0",
                vec![
                    (
                        dir.path().join("b.gguf"),
                        ResolvedFile::stand_in("b.gguf", 7),
                    ),
                    (vae, companion),
                ],
            ),
            None,
        )
        .await
        .unwrap();

    assert_eq!(record_of(&library, 1, &vae_record).unwrap().size, 300);
    assert_eq!(
        record_of(&library, 2, &vae_record),
        None,
        "the unlinked companion is not its file"
    );
}

#[tokio::test]
async fn a_download_is_named_for_its_repository_and_keeps_its_label() {
    let library = Arc::new(MemoryLibrary::default());
    let first = ResolvedFile::stand_in("llama-00001-of-00004.gguf", 1);
    let mut sharded = download("Q8_0", vec![(PathBuf::new(), first)]);
    sharded.hf_file_entries = (1..=4)
        .map(|n| ResolvedFile::stand_in(format!("llama-0000{n}-of-00004.gguf"), 1))
        .collect();
    sharded.all_paths = sharded
        .hf_file_entries
        .iter()
        .map(|file| PathBuf::from("/models").join(&file.path))
        .collect();
    sharded.primary_path = sharded.all_paths[0].clone();
    sharded.file_paths = Some(sharded.all_paths.clone());
    sharded.is_sharded = true;

    let model = registrar(&library)
        .register_model(&sharded, None)
        .await
        .unwrap()
        .model;

    assert_eq!(model.name, "a");
    assert_eq!(model.hf_repo_id.as_deref(), Some("owner/a-GGUF"));
    assert_eq!(model.variant_label.as_deref(), Some("Q8_0"));
    assert_eq!(
        model.file_type, None,
        "the label is never taken for the type"
    );
    assert_eq!(library.records().len(), 4);
}
