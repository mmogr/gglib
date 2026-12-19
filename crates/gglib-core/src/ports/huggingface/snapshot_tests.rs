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
