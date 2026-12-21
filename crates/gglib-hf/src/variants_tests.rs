//! A repository's variants, grouped and labelled from real Hub listings, as
//! a snapshot of the repository gives them.
//!
//! Each fixture is a repository's tree as
//! `https://huggingface.co/api/models/<repo>/tree/main?recursive=true`
//! answered it on 2026-11-02 (`DavidAU`'s and mradermacher's gemma on
//! 2026-11-12, Unsloth's Qwen4 on 2026-12-13), kept to each entry's type,
//! path and size.

use gglib_core::ports::huggingface::{
    HfQuantInfo, LabelMismatch, match_label, said_as_a_quantization,
};

use gglib_core::ports::huggingface::RepoSnapshot;
use serde_json::json;

use super::snapshot_from_json;

/// The snapshot of a repository whose files are `files`, each a path and a
/// size, as the Hub's model info names them.
fn snapshot_of<'a>(files: impl IntoIterator<Item = (&'a str, u64)>) -> RepoSnapshot {
    let siblings: Vec<serde_json::Value> = files
        .into_iter()
        .map(|(path, size)| json!({"rfilename": path, "size": size}))
        .collect();
    snapshot_from_json(
        &json!({"id": "o/r", "sha": "c1", "siblings": siblings}),
        "o/r",
    )
    .unwrap()
}

/// The snapshot of the repository whose tree is `tree`: its files, each with
/// its size.
fn listed_snapshot(tree: &str) -> RepoSnapshot {
    let tree: serde_json::Value = serde_json::from_str(tree).unwrap();
    let files = tree
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["type"] == "file");
    snapshot_of(files.map(|entry| {
        (
            entry["path"].as_str().unwrap(),
            entry["size"].as_u64().unwrap(),
        )
    }))
}

/// The variants of the listing `tree`.
fn listed(tree: &str) -> Vec<HfQuantInfo> {
    listed_snapshot(tree).variants()
}

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("variants_fixtures/", $name, ".json"))
    };
}

fn labels(variants: &[HfQuantInfo]) -> Vec<&str> {
    variants.iter().map(|v| v.label.as_str()).collect()
}

/// The labels of `variants` a search says as quantisations.
fn said(variants: &[HfQuantInfo]) -> Vec<&str> {
    variants
        .iter()
        .filter(|v| said_as_a_quantization(v))
        .map(|v| v.label.as_str())
        .collect()
}

fn shards(variants: &[HfQuantInfo], label: &str) -> usize {
    variants
        .iter()
        .find(|v| v.label == label)
        .unwrap_or_else(|| panic!("no {label}"))
        .shard_count()
}

#[test]
fn hauhaucs_keeps_its_k_p_line_its_iq_line_and_its_draft() {
    let variants = listed(fixture!(
        "HauhauCS_Qwen3.8-27B-Uncensored-HauhauCS-Aggressive-MTP-GGUF"
    ));

    assert_eq!(
        labels(&variants),
        [
            "FastMTP-32K",
            "IQ2_M",
            "IQ3_M",
            "IQ3_XS",
            "IQ4_XS",
            "Q2_K_P",
            "Q3_K_P",
            "Q4_K_P",
            "Q5_K_P",
            "Q6_K_P",
            "Q8_K_P",
            "mmproj-Qwen3.8-27B-Uncensored-HauhauCS-Aggressive-BF16",
        ]
    );
    assert!(variants.iter().all(|v| v.shard_count() == 1));
}

#[test]
fn unsloth_keeps_its_dynamic_quants_apart_from_the_plain_ones() {
    let variants = listed(fixture!("unsloth_Qwen3-30B-A3B-GGUF"));

    let labels = labels(&variants);
    for label in [
        "UD-Q4_K_XL",
        "UD-Q8_K_XL",
        "UD-IQ1_M",
        "Q4_K_M",
        "Q8_0",
        "IQ4_NL",
    ] {
        assert!(labels.contains(&label), "{label} in {labels:?}");
    }
    assert_eq!(shards(&variants, "BF16"), 2);
    assert_eq!(variants.len(), 26);
}

#[test]
fn deepseek_v3_1_is_a_folder_of_shards_per_variant() {
    let variants = listed(fixture!("unsloth_DeepSeek-V3.1-GGUF"));

    assert_eq!(shards(&variants, "UD-Q8_K_XL"), 17);
    assert_eq!(shards(&variants, "BF16"), 30);
    assert_eq!(shards(&variants, "UD-TQ1_0"), 1);
    assert_eq!(shards(&variants, "Q2_K_L"), 5);
    assert_eq!(variants.len(), 27);
    let bf16 = variants.iter().find(|v| v.label == "BF16").unwrap();
    assert_eq!(
        bf16.file_paths.first().map(String::as_str),
        Some("BF16/DeepSeek-V3.1-BF16-00001-of-00030.gguf")
    );
}

#[test]
fn bartowski_labels_every_variant_by_its_quant() {
    let variants = listed(fixture!("bartowski_Qwen_Qwen3-30B-A3B-GGUF"));

    assert_eq!(
        labels(&variants),
        [
            "BF16", "IQ2_M", "IQ2_S", "IQ2_XS", "IQ2_XXS", "IQ3_M", "IQ3_XS", "IQ3_XXS", "IQ4_NL",
            "IQ4_XS", "Q2_K", "Q2_K_L", "Q3_K_L", "Q3_K_M", "Q3_K_S", "Q3_K_XL", "Q4_0", "Q4_1",
            "Q4_K_L", "Q4_K_M", "Q4_K_S", "Q5_K_L", "Q5_K_M", "Q5_K_S", "Q6_K", "Q6_K_L", "Q8_0",
        ],
        "bartowski's `bf16` is spelt as every other repository's"
    );
    assert_eq!(shards(&variants, "BF16"), 2);
}

#[test]
fn mradermacher_imatrix_quants_are_labelled_past_the_i1_prefix() {
    let variants = listed(fixture!("mradermacher_Qwen3-30B-A3B-i1-GGUF"));

    assert_eq!(
        labels(&variants),
        [
            "IQ3_M", "IQ3_S", "IQ3_XS", "IQ3_XXS", "IQ4_XS", "Q2_K", "Q3_K_L", "Q3_K_M", "Q3_K_S",
            "Q4_0", "Q4_1", "Q4_K_M", "Q4_K_S", "Q5_K_M", "Q5_K_S", "Q6_K",
        ]
    );
}

#[test]
fn mia_keeps_each_mtp_head_beside_its_model() {
    let variants = listed(fixture!("Mia-AiLab_Gemmable-4-12B-MTP-GGUF"));

    assert_eq!(
        labels(&variants),
        [
            "Q4_K_M",
            "Q4_K_M-mtp",
            "Q6_K",
            "Q6_K-mtp",
            "Q8_0",
            "Q8_0-mtp",
            "fp16-mtp"
        ]
    );
    let labels = labels(&variants);
    assert_eq!(match_label(labels.iter().copied(), "Q8_0"), Ok("Q8_0"));
}

#[test]
fn unsloth_mtp_models_are_labelled_with_their_ud_prefix() {
    let variants = listed(fixture!("unsloth_Qwen3.6-35B-A3B-MTP-GGUF"));

    let labels = labels(&variants);
    for label in [
        "UD-Q4_K_XL",
        "UD-Q6_K",
        "MXFP4_MOE",
        "Q8_0",
        "BF16",
        "mmproj-BF16",
        "mmproj-F16",
        "mmproj-F32",
    ] {
        assert!(labels.contains(&label), "{label} in {labels:?}");
    }
    assert_eq!(shards(&variants, "BF16"), 2);
    assert_eq!(
        match_label(labels.iter().copied(), "ud-q4_k_xl"),
        Ok("UD-Q4_K_XL")
    );
    assert_eq!(
        match_label(labels.iter().copied(), "Q4_K_XL"),
        Ok("UD-Q4_K_XL")
    );
    assert_eq!(match_label(labels.iter().copied(), "bf16"), Ok("BF16"));
}

#[test]
fn a_lone_variant_is_labelled_by_its_whole_name() {
    let variants = listed(fixture!("google_gemma-3-1b-it-qat-q4_0-gguf"));

    assert_eq!(labels(&variants), ["gemma-3-1b-it-Q4_0"]);
}

/// `DavidAU` ships two lines, `INSTRUCT` and `Thinking`, each with a quant
/// its uploader spelt `Q6_k`, and three projectors: the lines keep their
/// words, the quant is spelt `Q6_K`, and no projector is said as a
/// quantisation.
#[test]
fn davidau_spells_its_quants_one_way_and_says_no_projector() {
    let variants = listed(fixture!(
        "DavidAU_gemma-4-31B-it-Mystery-Fine-Tune-HERETIC-UNCENSORED-Thinking-Instruct-GGUF"
    ));

    assert_eq!(
        labels(&variants),
        [
            "INSTRUCT-Q4_K_S",
            "INSTRUCT-Q6_K",
            "Thinking-Q4_K_S",
            "Thinking-Q6_K",
            "mmproj-BF16",
            "mmproj-F16",
            "mmproj-F32",
        ]
    );
    assert_eq!(
        said(&variants),
        [
            "INSTRUCT-Q4_K_S",
            "INSTRUCT-Q6_K",
            "Thinking-Q4_K_S",
            "Thinking-Q6_K"
        ]
    );
    let q6 = listed_snapshot(fixture!(
        "DavidAU_gemma-4-31B-it-Mystery-Fine-Tune-HERETIC-UNCENSORED-Thinking-Instruct-GGUF"
    ))
    .variant_files("thinking-q6_k")
    .unwrap();
    assert_eq!(
        q6[0].path, "gemma-4-31B-Mystery-Fine-Tune-HERETIC-UNCENSORED-Thinking-Q6_k.gguf",
        "a request in any case still names the uploader's file"
    );
}

/// mradermacher's importance matrix beside its `i1` quants is a variant of
/// its own, labelled by its whole name, and not said as a quantisation.
#[test]
fn mradermacher_says_no_importance_matrix() {
    let variants = listed(fixture!(
        "mradermacher_gemma-3-12b-it-vl-GLM-4.7-Flash-INSTRUCT-Thinking-Hybrid-Heretic-Uncensored-i1-GGUF"
    ));

    let matrix =
        "gemma-3-12b-it-vl-GLM-4.7-Flash-INSTRUCT-Thinking-Hybrid-Heretic-Uncensored.imatrix";
    assert!(labels(&variants).contains(&matrix));
    let said = said(&variants);
    assert_eq!(said.len(), variants.len() - 1);
    assert!(!said.contains(&matrix), "{said:?}");
    assert!(
        said.contains(&"IQ4_XS") && said.contains(&"Q6_K"),
        "{said:?}"
    );
}

/// The pairs a quant pattern once merged as shards of one download stay
/// apart, and each is asked for by its own label.
#[test]
fn neighbouring_quants_stay_distinct_variants() {
    let snapshot = snapshot_of(
        [
            "model-Q6_K.gguf",
            "model-Q6_K_P.gguf",
            "model-Q2_K.gguf",
            "model-Q2_K_S.gguf",
            "model-Q2_K_P.gguf",
            "model-Q4_0.gguf",
            "model-Q4_0_4_4.gguf",
            "model-UD-Q4_K_XL.gguf",
            "model-Q4_K_XL.gguf",
        ]
        .map(|path| (path, 1)),
    );

    let variants = snapshot.variants();

    assert!(variants.iter().all(|v| v.shard_count() == 1));
    for label in [
        "Q6_K",
        "Q6_K_P",
        "Q2_K",
        "Q2_K_S",
        "Q2_K_P",
        "Q4_0",
        "Q4_0_4_4",
        "UD-Q4_K_XL",
        "Q4_K_XL",
    ] {
        let files = snapshot.variant_files(label).unwrap();
        assert_eq!(files.len(), 1, "{label}");
        assert_eq!(files[0].path, format!("model-{label}.gguf"));
    }
}

/// A repository of just a quant and its longer neighbour: the shared part
/// is the whole of one name, and each keeps its quant whole and is asked
/// for by it, never the other.
#[test]
fn a_two_file_repository_of_neighbouring_quants_keeps_both_whole() {
    for (short, long) in [("Q6_K", "Q6_K_P"), ("Q4_0", "Q4_0_4_4")] {
        let (short_file, long_file) = (format!("model-{short}.gguf"), format!("model-{long}.gguf"));
        let snapshot = snapshot_of([(short_file.as_str(), 1), (long_file.as_str(), 1)]);

        let variants = snapshot.variants();

        assert_eq!(labels(&variants), [short, long]);
        for label in [short, long] {
            let chosen = snapshot.variant_files(label).unwrap();
            assert_eq!(chosen[0].path, format!("model-{label}.gguf"));
        }
    }
}

/// Unsloth's Qwen4 holds two drafts named ahead of the model's name
/// (`MTP/dflash-Qwen4-35B-A3B-Q4_K_M`): the models are labelled by their
/// quant, and the drafts, the MTP heads and the projectors by their whole
/// names. `Q4_K_M`, which a model's label and a draft's both hold as a token,
/// names neither.
#[test]
fn unsloth_qwen4_labels_its_models_short_beside_drafts_named_ahead() {
    let variants = listed(fixture!("unsloth_Qwen4-35B-A3B-GGUF"));

    assert_eq!(
        labels(&variants),
        [
            "BF16",
            "Q8_0",
            "UD-IQ1_M",
            "UD-IQ1_S",
            "UD-IQ2_M",
            "UD-IQ2_S",
            "UD-IQ2_XS",
            "UD-IQ2_XXS",
            "UD-IQ3_S",
            "UD-IQ3_XXS",
            "UD-IQ4_NL",
            "UD-IQ4_XS",
            "UD-Q2_K_XL",
            "UD-Q3_K_XL",
            "UD-Q4_K_M",
            "UD-Q4_K_S",
            "UD-Q4_K_XL",
            "UD-Q5_K_M",
            "UD-Q5_K_S",
            "UD-Q5_K_XL",
            "UD-Q6_K",
            "UD-Q6_K_XL",
            "UD-Q8_K_XL",
            "dflash-Qwen4-35B-A3B-Q4_K_M",
            "dflash-Qwen4-35B-A3B-Q8_0",
            "mmproj-BF16",
            "mmproj-F16",
            "mmproj-F32",
            "mtp-Qwen4-35B-A3B-BF16",
            "mtp-Qwen4-35B-A3B-Q4_K",
            "mtp-Qwen4-35B-A3B-Q5_K",
            "mtp-Qwen4-35B-A3B-Q6_K",
            "mtp-Qwen4-35B-A3B-Q8_0",
        ]
    );
    assert_eq!(shards(&variants, "BF16"), 3);
    assert_eq!(shards(&variants, "UD-Q4_K_M"), 2);
    assert_eq!(shards(&variants, "dflash-Qwen4-35B-A3B-Q4_K_M"), 1);

    let labels = labels(&variants);
    assert_eq!(match_label(labels.iter().copied(), "Q8_0"), Ok("Q8_0"));
    assert_eq!(match_label(labels.iter().copied(), "BF16"), Ok("BF16"));
    assert_eq!(
        match_label(labels.iter().copied(), "UD-Q4_K_M"),
        Ok("UD-Q4_K_M")
    );
    assert_eq!(
        match_label(labels.iter().copied(), "Q4_K_M"),
        Err(LabelMismatch::Ambiguous(vec![
            "UD-Q4_K_M".to_owned(),
            "dflash-Qwen4-35B-A3B-Q4_K_M".to_owned(),
        ]))
    );
}

/// The paths of `variants`' variant labelled `label`.
fn files_of<'a>(variants: &'a [HfQuantInfo], label: &str) -> &'a [String] {
    &variants
        .iter()
        .find(|v| v.label == label)
        .unwrap_or_else(|| panic!("no {label} variant"))
        .file_paths
}

/// Unsloth's Qwen3.8-27B, listed on 2026-10-04: each projector is a variant
/// of its own, and `BF16` is its two weights shards without
/// `mmproj-BF16.gguf` as a third.
#[test]
fn no_projector_of_unsloths_qwen_is_a_shard_of_the_weights() {
    let variants = listed(fixture!("unsloth_Qwen3.8-27B-GGUF"));

    assert_eq!(files_of(&variants, "mmproj-BF16"), ["mmproj-BF16.gguf"]);
    assert_eq!(files_of(&variants, "mmproj-F16"), ["mmproj-F16.gguf"]);
    assert_eq!(
        files_of(&variants, "BF16"),
        [
            "BF16/Qwen3.8-27B-BF16-00001-of-00002.gguf",
            "BF16/Qwen3.8-27B-BF16-00002-of-00002.gguf"
        ]
    );
    assert_eq!(shards(&variants, "BF16"), 2);
    let bf16 = variants.iter().find(|v| v.label == "BF16").unwrap();
    assert_eq!(bf16.total_size, 49_986_159_616 + 4_671_576_000);
    assert_eq!(files_of(&variants, "Q8_0"), ["Qwen3.8-27B-Q8_0.gguf"]);
}

/// The importance matrix and the MTP head are variants of their own, named
/// whole: their names take no part in the prefix the others share.
#[test]
fn no_sidecar_of_unsloths_qwen_is_a_shard_of_the_weights() {
    let variants = listed(fixture!("unsloth_Qwen3.8-27B-GGUF"));

    assert_eq!(files_of(&variants, "Q4_0"), ["Qwen3.8-27B-Q4_0.gguf"]);
    assert_eq!(files_of(&variants, "UD-Q6_K"), ["Qwen3.8-27B-UD-Q6_K.gguf"]);
    assert_eq!(
        files_of(&variants, "imatrix_unsloth"),
        ["imatrix_unsloth.gguf"]
    );
    assert_eq!(
        files_of(&variants, "mtp-Qwen3.8-27B-Q4_0"),
        ["MTP/mtp-Qwen3.8-27B-Q4_0.gguf"]
    );
    assert_eq!(variants.len(), 30 - 1, "the two BF16 shards are one");
}

/// The files a request names in Unsloth's Qwen: by label in any case, a
/// label's quant alone, and none for a request several labels hold.
#[test]
fn the_files_a_request_names_in_unsloths_qwen() {
    let snapshot = listed_snapshot(fixture!("unsloth_Qwen3.8-27B-GGUF"));
    let paths = |label: &str| -> Vec<String> {
        snapshot
            .variant_files(label)
            .unwrap()
            .into_iter()
            .map(|file| file.path)
            .collect()
    };

    assert_eq!(
        paths("bf16"),
        [
            "BF16/Qwen3.8-27B-BF16-00001-of-00002.gguf",
            "BF16/Qwen3.8-27B-BF16-00002-of-00002.gguf"
        ]
    );
    assert_eq!(paths("Q4_K_XL"), ["Qwen3.8-27B-UD-Q4_K_XL.gguf"]);
    assert_eq!(
        paths("F16"),
        ["mmproj-F16.gguf"],
        "the one label holding F16 is the projector's, which its header refuses"
    );
    assert!(snapshot.variant_files("Q4_K").is_err(), "several hold it");
}
