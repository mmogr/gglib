//! The local-file import path takes a model's type from its header, through
//! the real `GgufParser`, and never from its name: a file is imported under
//! whatever name its owner gave it.

mod common;

use std::sync::Arc;

use common::setup_test_pool;

use gglib_core::domain::gguf::GgufValue;
use gglib_core::ports::huggingface::variants_of;
use gglib_core::services::{ImportMode, ModelService};
use gglib_db::SqliteModelRepository;
use gglib_gguf::{GgufParser, write_gguf};

#[tokio::test]
async fn local_import_takes_the_type_from_the_header_not_the_name() {
    let pool = setup_test_pool().await.unwrap();
    let repo = Arc::new(SqliteModelRepository::new(pool));
    let service = ModelService::new(repo);

    let dir = tempfile::tempdir().unwrap();
    let named = dir.path().join("qwen3-8b-UD-Q4_K_XL.gguf");
    write_gguf(
        &named,
        &[
            (
                "general.architecture",
                GgufValue::String("qwen3".to_owned()),
            ),
            ("general.file_type", GgufValue::U32(7)),
        ],
        &[],
        0,
    );
    let unstated = dir.path().join("qwen3-8b-Q6_K.gguf");
    write_gguf(
        &unstated,
        &[(
            "general.architecture",
            GgufValue::String("qwen3".to_owned()),
        )],
        &[],
        0,
    );

    let parser = GgufParser::new();
    let import = |path| service.import_from_file(path, &parser, None, ImportMode::Fresh);
    assert_eq!(import(&named).await.unwrap().quant_label(), Some("Q8_0"));
    assert_eq!(import(&unstated).await.unwrap().quant_label(), None);
}

/// A model whose facts were not read as it was added, its file unreadable
/// then, has them read by a retag, summed over every shard of a split; a
/// retag that finds them stored reads nothing more.
#[tokio::test]
async fn a_retag_reads_the_facts_of_a_model_that_has_none() {
    let pool = setup_test_pool().await.unwrap();
    let repo = Arc::new(SqliteModelRepository::new(pool));
    let service = ModelService::new(repo);
    let parser = GgufParser::new();
    let dir = tempfile::tempdir().unwrap();

    // 64 weights in 48 bytes and 64 in 80: 8 bits each, together.
    let first = dir.path().join("big-00001-of-00002.gguf");
    let second = dir.path().join("big-00002-of-00002.gguf");
    let pairs = [
        ("general.file_type", GgufValue::U32(7)),
        ("split.count", GgufValue::U16(2)),
    ];
    write_gguf(&first, &pairs, &[("a.weight", &[8, 8])], 48);
    write_gguf(&second, &[], &[("b.weight", &[8, 8])], 80);
    let mut model = service
        .import_from_file(&first, &parser, None, ImportMode::Fresh)
        .await
        .unwrap();
    model.file_type = None;
    model.bits_per_weight = None;
    service.update(&model).await.unwrap();

    let diff = service.retag_model(model.id, &parser, false).await.unwrap();

    assert!(diff.is_some_and(|diff| diff.facts_read && diff.is_changed()));
    let read = service.get_by_id(model.id).await.unwrap().unwrap();
    assert_eq!(read.quant_label(), Some("Q8_0"));
    assert_eq!(read.bits_per_weight, Some(8.0));
    let again = service.retag_model(model.id, &parser, false).await.unwrap();
    assert_eq!(again, None, "nothing is left to read");
}

/// A repository that holds one file labels its variant by the whole file
/// name, which names no type: the label is kept for the Hub, and the
/// header's type is what the model shows.
#[tokio::test]
async fn a_one_file_repositorys_label_shows_the_headers_type() {
    let pool = setup_test_pool().await.unwrap();
    let repo = Arc::new(SqliteModelRepository::new(pool));
    let service = ModelService::new(repo);
    let dir = tempfile::tempdir().unwrap();

    let path = dir.path().join("z_image_nsfw_v2-Q8_0.gguf");
    write_gguf(&path, &[("general.file_type", GgufValue::U32(7))], &[], 0);
    let variants = variants_of([("z_image_nsfw_v2-Q8_0.gguf", 1)]);
    let label = variants[0].label.clone();
    assert_eq!(
        label, "z_image_nsfw_v2-Q8_0",
        "the whole name, as the Hub lists it"
    );

    let mut model = service
        .import_from_file(&path, &GgufParser::new(), None, ImportMode::Fresh)
        .await
        .unwrap();
    model.variant_label = Some(label.clone());
    service.update(&model).await.unwrap();

    let read = service.get_by_id(model.id).await.unwrap().unwrap();
    assert_eq!(read.quant_label(), Some("Q8_0"));
    assert_eq!(read.variant_label, Some(label), "the Hub's label is kept");
}
