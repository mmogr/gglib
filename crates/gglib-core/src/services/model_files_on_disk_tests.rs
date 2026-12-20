//! Tests for [`files_on_disk`].

use std::path::Path;

use super::*;
use crate::domain::{ComponentRole, ModelComponent, ModelFileRole, NewModel};

fn record(index: i32, path: &str, role: ModelFileRole) -> ModelFile {
    ModelFile {
        model_id: 1,
        file_index: index,
        file_path: path.to_owned(),
        role,
        size: 1,
        sha256: "0".repeat(64),
    }
}

fn model(weights: &Path) -> Model {
    let new = NewModel::new(
        "m".to_owned(),
        weights.to_path_buf(),
        None,
        chrono::Utc::now(),
    );
    Model::stored(1, &new)
}

/// A sharded model uses every shard, though only its first is its file;
/// its projector, its component link and each file a record names, each
/// once, resolved as the file system resolves it.
#[test]
fn a_model_uses_its_shards_projector_links_and_records_each_once() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("o_r");
    std::fs::create_dir_all(folder.join("BF16")).unwrap();
    let shards = ["BF16/m-00001-of-00002.gguf", "BF16/m-00002-of-00002.gguf"];
    for name in shards.iter().chain(&["mmproj.gguf", "extra.gguf"]) {
        std::fs::write(folder.join(name), b"x").unwrap();
    }
    let vae = dir.path().join("vae.safetensors");
    std::fs::write(&vae, b"v").unwrap();
    let mut model = model(&folder.join(shards[0]));
    model.projector_path = Some(folder.join("mmproj.gguf"));
    model.components = vec![ModelComponent {
        role: ComponentRole::Vae,
        path: vae.clone(),
    }];
    let records = [
        record(0, shards[0], ModelFileRole::Weights),
        record(1, shards[1], ModelFileRole::Weights),
        record(2, "mmproj.gguf", ModelFileRole::Projector),
        record(3, "extra.gguf", ModelFileRole::Weights),
    ];

    let files = files_on_disk(&model, &records);

    let resolved: Vec<_> = files.iter().map(|f| f.resolved.clone()).collect();
    let expected: Vec<_> = [
        folder.join(shards[0]),
        folder.join(shards[1]),
        folder.join("mmproj.gguf"),
        vae,
        folder.join("extra.gguf"),
    ]
    .iter()
    .map(|p| resolved_or_literal(p))
    .collect();
    assert_eq!(resolved, expected);
    let recorded: Vec<_> = files.iter().map(|f| f.record.as_deref()).collect();
    assert_eq!(
        recorded,
        [
            Some(shards[0]),
            Some(shards[1]),
            Some("mmproj.gguf"),
            None,
            Some("extra.gguf")
        ]
    );
}

/// Two names with no file are one when they differ by case alone, which a
/// disk may ignore once there is a file; a file and a name with none are two.
#[test]
fn names_with_no_file_are_compared_ignoring_case() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    std::fs::write(path("there.gguf"), b"x").unwrap();

    assert_eq!(same_file(&path("a.gguf"), &path("A.gguf")), Some(true));
    assert_eq!(same_file(&path("a.gguf"), &path("b.gguf")), Some(false));
    assert_eq!(same_file(&path("there.gguf"), &path("a.gguf")), Some(false));
}
