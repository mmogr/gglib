//! Tests for [`snapshot_from_json`]: the Hub's recorded answers, and the
//! answers it can give, read as a repository's snapshot.

use serde_json::{Value, json};

use super::snapshot_from_json;
use crate::error::HfError;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("snapshot_fixtures/", $name, ".json"))
    };
}

fn recorded(answer: &str) -> Value {
    serde_json::from_str(answer).expect("a recorded answer is JSON")
}

/// The digest of each of `paths` in `answer`'s snapshot.
fn digests<'a>(answer: &Value, paths: &[&'a str]) -> Vec<(&'a str, Option<String>)> {
    let snapshot = snapshot_from_json(answer, "o/r").unwrap();
    paths
        .iter()
        .map(|path| {
            let file = snapshot.file(path).unwrap_or_else(|| panic!("no {path}"));
            (*path, file.sha256.clone())
        })
        .collect()
}

/// `ggml-org/tinygemma3-GGUF` reads as its commit, its model and its
/// projector with their sizes and SHA-256, and the files of its `test/`
/// folder, which have none.
#[test]
fn a_recorded_answer_is_its_commit_and_every_file_with_its_digest() {
    let answer = recorded(fixture!("ggml-org_tinygemma3-GGUF"));

    let snapshot = snapshot_from_json(&answer, "o/r").unwrap();

    assert_eq!(snapshot.commit, "c287502cd9e278dac8eed805c112cce5d0081e0b");
    assert_eq!(snapshot.model_id(), "ggml-org/tinygemma3-GGUF");
    assert_eq!(snapshot.info.architecture.as_deref(), Some("gemma3"));
    assert!(snapshot.info.tags.contains(&"conversational".to_owned()));
    let files: Vec<(&str, u64, Option<&str>)> = snapshot
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.size, f.sha256.as_deref()))
        .collect();
    assert_eq!(
        files,
        [
            ("README.md", 203, None),
            (
                "mmproj-tinygemma3.gguf",
                1_039_072,
                Some("93c2ba8c34574dd8f2dfda64931fc20943de2f941bfe03e6e9eca68951b80604")
            ),
            ("test/0_cat.png", 3187, None),
            ("test/1_ship.png", 2773, None),
            (
                "tinygemma3-Q8_0.gguf",
                47_227_552,
                Some("7566ae7219c93ea2ecc692a931ee122d30c55261d0e2c3347acb8b939d2e9abd")
            ),
        ]
    );
    let labels: Vec<String> = snapshot.variants().into_iter().map(|v| v.label).collect();
    assert_eq!(labels, ["mmproj-tinygemma3", "tinygemma3-Q8_0"]);
}

/// A gated repository's answer, asked with no token, carries its digests.
#[test]
fn a_gated_repositorys_answer_carries_its_digests() {
    let answer = recorded(fixture!("google_gemma-3-1b-it-qat-q4_0-gguf"));

    assert_eq!(
        digests(&answer, &["gemma-3-1b-it-q4_0.gguf"]),
        [(
            "gemma-3-1b-it-q4_0.gguf",
            Some("95e5b8d891cd6a794f66c2a6fb59a41e9562b4660560b854274eceffb628b22a".to_owned())
        )]
    );
}

/// A GGUF kept outside LFS has only a git hash, which is no SHA-256 of its
/// bytes: it has none, beside one in LFS that has its own.
#[test]
fn a_file_outside_lfs_has_no_digest() {
    let answer = recorded(fixture!("audio-cpp_audio.cpp-gguf"));

    let found = digests(
        &answer,
        &[
            "PulseVAD-GGUF/pulsevad-2.1k-f32.gguf",
            "AST-AudioSet-GGUF/ast-audioset-f32.gguf",
        ],
    );

    assert_eq!(found[0].1, None);
    assert_eq!(
        found[1].1.as_deref(),
        Some("b1ad5f36591f9e38d16cb3544d6b3b27a0c61cbcb00de171df78ed179c789b56")
    );
}

/// Only 64 hex characters are a SHA-256: asterisks, a short hash, a git
/// hash and a value that is no string are none.
#[test]
fn only_64_hex_characters_are_a_digest() {
    let hex = "ab".repeat(32);
    let answer = |lfs: Value| {
        json!({
            "id": "o/r",
            "sha": "c1",
            "siblings": [{"rfilename": "m.gguf", "size": 5, "lfs": lfs}],
        })
    };
    let digest_of = |lfs: Value| {
        snapshot_from_json(&answer(lfs), "o/r").unwrap().files[0]
            .sha256
            .clone()
    };

    assert_eq!(digest_of(json!({ "sha256": hex })), Some(hex.clone()));
    for not_one in [
        json!({ "sha256": "*".repeat(64) }),
        json!({ "sha256": &hex[..63] }),
        json!({ "sha256": format!("{hex}0") }),
        json!({ "sha256": format!("{}zz", &hex[..62]) }),
        json!({ "oid": hex }),
        json!({ "sha256": 42 }),
    ] {
        assert_eq!(digest_of(not_one.clone()), None, "{not_one}");
    }
}

/// A variant two folders down is listed with its shards, beside one at the
/// root.
#[test]
fn a_file_two_folders_down_is_a_variant() {
    let answer = json!({
        "id": "o/X-GGUF",
        "sha": "c1",
        "siblings": [
            {"rfilename": "X-Q4_K_M.gguf", "size": 4},
            {"rfilename": "deep/Q8_0/X-Q8_0-00001-of-00002.gguf", "size": 5},
            {"rfilename": "deep/Q8_0/X-Q8_0-00002-of-00002.gguf", "size": 3},
        ],
    });

    let variants = snapshot_from_json(&answer, "o/r").unwrap().variants();

    let shapes: Vec<(&str, usize)> = variants
        .iter()
        .map(|v| (v.label.as_str(), v.shard_count()))
        .collect();
    assert_eq!(shapes, [("Q4_K_M", 1), ("Q8_0", 2)]);
}

/// An answer that names no commit, a commit that is no string or an empty
/// one, is an invalid response: no branch name stands in for it.
#[test]
fn an_answer_that_names_no_commit_is_an_invalid_response() {
    let with_sha = |sha| json!({"id": "TheBloke/Llama-2-7B-GGUF", "sha": sha});
    let answers = [
        json!({"id": "TheBloke/Llama-2-7B-GGUF"}),
        with_sha(json!(null)),
        with_sha(json!(42)),
        with_sha(json!("")),
    ];

    for answer in answers {
        let read = snapshot_from_json(&answer, "o/r");

        assert!(
            matches!(read, Err(HfError::InvalidResponse { .. })),
            "{answer}: {read:?}"
        );
    }
}
