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

/// The paths of `variant`'s files.
fn paths(variant: Option<HfQuantInfo>) -> Vec<String> {
    variant.map(|v| v.file_paths).unwrap_or_default()
}

/// A second size uploaded beside a lone file cuts the label they share: the
/// model downloaded before is still found, by its file.
#[test]
fn a_models_variant_is_found_by_its_file_whatever_it_is_labelled_now() {
    let alone = snapshot(vec![hub_file("tiny-Q8_0.gguf", 8, "a")]);
    let stored = alone.variants().remove(0).label;
    assert_eq!(stored, "tiny-Q8_0");
    let joined = snapshot(vec![
        hub_file("tiny-Q8_0.gguf", 8, "a"),
        hub_file("tiny-Q4_K_M.gguf", 4, "b"),
    ]);

    let found = joined
        .stored_variant(Some("tiny-Q8_0.gguf"), &stored)
        .unwrap();

    assert_eq!(found.label, "Q8_0");
    assert_eq!(found.file_paths, ["tiny-Q8_0.gguf"]);
    assert_eq!(
        paths(joined.variant_of_weights("tiny-Q8_0.gguf")),
        ["tiny-Q8_0.gguf"]
    );
}

/// The same weights split into other parts are the same variant, found by
/// the path less its numbering.
#[test]
fn a_variant_split_into_other_parts_is_found_by_its_stem() {
    let split = snapshot(vec![
        hub_file("Q8_0/X-00001-of-00002.gguf", 5, "a"),
        hub_file("Q8_0/X-00002-of-00002.gguf", 3, "b"),
        hub_file("Q4/X-Q4.gguf", 2, "c"),
    ]);

    for stored in ["Q8_0/X.gguf", "Q8_0/X-00001-of-00003.gguf"] {
        assert_eq!(
            paths(split.variant_of_weights(stored)),
            ["Q8_0/X-00001-of-00002.gguf", "Q8_0/X-00002-of-00002.gguf"],
            "{stored}"
        );
    }
}

/// Two variants that share the path less its numbering tell nothing: the
/// file finds neither, and only the exact path or the label does.
#[test]
fn a_stem_two_variants_share_finds_neither() {
    let both = snapshot(vec![
        hub_file("X.gguf", 9, "whole"),
        hub_file("X-00001-of-00002.gguf", 5, "a"),
        hub_file("X-00002-of-00002.gguf", 4, "b"),
    ]);

    assert!(both.variant_of_weights("X-00001-of-00003.gguf").is_none());
    assert!(
        both.stored_variant(Some("X-00001-of-00003.gguf"), "gone")
            .is_err()
    );
    assert_eq!(paths(both.variant_of_weights("X.gguf")), ["X.gguf"]);
    assert_eq!(
        paths(both.variant_of_weights("X-00001-of-00002.gguf")).len(),
        2
    );
}

/// A renamed file is found by the model's label, and by nothing a request
/// would be read as: `Q4_K_M` is not `UD-Q4_K_M`, nor is it read from a
/// file's name.
#[test]
fn a_stored_label_is_compared_whole() {
    let renamed = snapshot(vec![
        hub_file("new/X-Q8_0.gguf", 8, "a"),
        hub_file("new/X-UD-Q4_K_M.gguf", 4, "b"),
    ]);

    let by_label = renamed.stored_variant(Some("old/X-Q8_0.gguf"), "q8_0");
    assert_eq!(by_label.unwrap().file_paths, ["new/X-Q8_0.gguf"]);
    assert!(
        renamed.variant_files("Q4_K_M").is_ok(),
        "a request names it"
    );
    for label in ["Q4_K_M", "X-UD-Q4_K_M"] {
        assert!(
            matches!(
                renamed.stored_variant(Some("old/X-Q4_K_M.gguf"), label),
                Err(HfPortError::QuantizationNotFound { .. })
            ),
            "{label}"
        );
    }
}

/// A variant's key is its files' path less the extension and the shard's
/// index, with the total kept: a lone file and a split of the same name are
/// two.
#[test]
fn a_variants_key_keeps_the_shard_total() {
    use crate::ports::huggingface::variant_key;

    let key = |path| variant_key(path);
    assert_eq!(key("a/X.gguf").as_deref(), Some("a/X"));
    assert_eq!(
        key("a/X-00001-of-00002.gguf").as_deref(),
        Some("a/X-of-00002")
    );
    assert_eq!(
        key("a/X-00002-of-00002.gguf"),
        key("a/X-00001-of-00002.gguf")
    );
    assert_ne!(
        key("a/X-00001-of-00003.gguf"),
        key("a/X-00001-of-00002.gguf")
    );
    assert_eq!(key("README.md"), None);
}
