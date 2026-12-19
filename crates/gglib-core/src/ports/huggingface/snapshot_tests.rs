//! Tests for [`RepoSnapshot`]: its variants, a variant's files and one file
//! by its path, read from the files it holds.

use super::*;
use crate::ports::huggingface::fake_hub::{hub_file, repo_info};

/// `owner/X-GGUF` at commit `c1`, holding `files`.
fn snapshot(files: Vec<HfFileInfo>) -> RepoSnapshot {
    RepoSnapshot {
        commit: "c1".to_owned(),
        info: repo_info("owner/X-GGUF"),
        files,
    }
}

/// A sharded variant two folders down, a root variant, a projector and a
/// file that is no GGUF.
fn nested() -> RepoSnapshot {
    snapshot(vec![
        hub_file("README.md", 10, "r"),
        hub_file("X-Q4_K_M.gguf", 4, "q4"),
        hub_file("deep/Q8_0/X-Q8_0-00002-of-00002.gguf", 3, "b"),
        hub_file("deep/Q8_0/X-Q8_0-00001-of-00002.gguf", 5, "a"),
        hub_file("mmproj-F16.gguf", 2, "p"),
    ])
}

#[test]
fn a_variant_two_folders_down_is_listed_with_its_shards() {
    let variants = nested().variants();

    let shapes: Vec<(&str, usize, u64)> = variants
        .iter()
        .map(|v| (v.label.as_str(), v.shard_count(), v.total_size))
        .collect();
    assert_eq!(
        shapes,
        [("Q4_K_M", 1, 4), ("Q8_0", 2, 8), ("mmproj-F16", 1, 2)]
    );
    assert!(variants.iter().all(|v| v.role.is_none()));
}

#[test]
fn a_variants_files_come_in_shard_order_with_their_digests() {
    let files = nested().variant_files("q8_0").unwrap();

    let found: Vec<(&str, Option<&str>)> = files
        .iter()
        .map(|f| (f.path.as_str(), f.sha256.as_deref()))
        .collect();
    assert_eq!(
        found,
        [
            ("deep/Q8_0/X-Q8_0-00001-of-00002.gguf", Some("a")),
            ("deep/Q8_0/X-Q8_0-00002-of-00002.gguf", Some("b")),
        ]
    );
}

#[test]
fn a_label_no_variant_holds_is_not_found_in_this_repository() {
    let refused = nested().variant_files("Q2_K");

    assert!(
        matches!(
            &refused,
            Err(HfPortError::QuantizationNotFound { model_id, quantization })
                if model_id == "owner/X-GGUF" && quantization == "Q2_K"
        ),
        "{refused:?}"
    );
}

#[test]
fn a_file_is_found_by_its_whole_path_alone() {
    let snapshot = nested();

    assert_eq!(snapshot.file("README.md").map(|f| f.size), Some(10));
    assert!(snapshot.file("X-Q8_0-00001-of-00002.gguf").is_none());
    assert!(snapshot.file("deep/Q8_0").is_none());
}

/// A plain quant is not an Unsloth Dynamic one that ends with it: each is
/// asked for by its own label, and gives its own file alone.
#[test]
fn a_plain_quant_and_its_dynamic_neighbour_are_each_their_own() {
    let snapshot = snapshot(vec![
        hub_file("model-Q6_K.gguf", 6, "plain"),
        hub_file("model-UD-Q6_K.gguf", 7, "dynamic"),
    ]);

    for (label, path) in [
        ("Q6_K", "model-Q6_K.gguf"),
        ("UD-Q6_K", "model-UD-Q6_K.gguf"),
    ] {
        let files = snapshot.variant_files(label).unwrap();
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, [path], "{label}");
    }
}

/// A projector named for the weights' quantization is a variant of its
/// own, never a second shard of the weights, and asking for the weights
/// gives the weights alone.
#[test]
fn a_projector_of_the_same_quantization_is_not_a_second_shard() {
    let snapshot = snapshot(vec![
        hub_file("X.Q8_0.gguf", 8_000, "w"),
        hub_file("X.mmproj-Q8_0.gguf", 600, "p"),
    ]);

    let variants = snapshot.variants();
    let shapes: Vec<(&str, &[String])> = variants
        .iter()
        .map(|v| (v.label.as_str(), v.file_paths.as_slice()))
        .collect();
    assert_eq!(
        shapes,
        [
            ("X.Q8_0", &["X.Q8_0.gguf".to_owned()][..]),
            ("X.mmproj-Q8_0", &["X.mmproj-Q8_0.gguf".to_owned()][..]),
        ]
    );
    let weights = snapshot.variant_files("Q8_0").unwrap();
    assert_eq!(weights.len(), 1);
    assert_eq!(weights[0].path, "X.Q8_0.gguf");
}
