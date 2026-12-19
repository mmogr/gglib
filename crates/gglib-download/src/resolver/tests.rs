//! Tests for the resolver: the group a download is made of.

use std::sync::Arc;

use gglib_core::domain::{ComponentRole, ImageFamily};
use gglib_core::download::GgufFileRole;
use gglib_core::ports::huggingface::fake_hub::{commit_of, stand_in_sha256};

use super::*;
use crate::quant_selector::QuantizationSelector;
use crate::test_hub::{ImageHeadParser, image_hub, repo_hub};
use crate::variant_reader::HubSource;

const REPO: &str = "owner/zeta-GGUF";

fn resolver(files: &[(&str, u64)]) -> HfQuantizationResolver {
    HfQuantizationResolver::new(Arc::new(repo_hub(REPO, files)), Arc::new(ImageHeadParser))
}

/// A selector over a repository of `files`, read through one hub.
fn selector(files: &[(&str, u64)]) -> QuantizationSelector {
    let hub = Arc::new(repo_hub(REPO, files));
    let parser = Arc::new(ImageHeadParser);
    QuantizationSelector::new(
        Arc::new(HfQuantizationResolver::new(hub.clone(), parser.clone())),
        Arc::new(HubSource {
            client: hub,
            parser,
        }),
    )
}

async fn resolve(files: &[(&str, u64)], label: &str) -> Resolution {
    resolver(files).resolve(REPO, label).await.unwrap()
}

fn paths(resolution: &Resolution) -> Vec<&str> {
    resolution.files.iter().map(|f| f.path.as_str()).collect()
}

const THREE_SHARDS: [(&str, u64); 3] = [
    ("zeta.Q8_0-00001-of-00003.gguf", 1_000),
    ("zeta.Q8_0-00002-of-00003.gguf", 1_000),
    ("zeta.Q8_0-00003-of-00003.gguf", 500),
];

// ── The group ────────────────────────────────────────────────────────────

/// The projector's name sorts before the weights'. The weights are still the
/// first file, which is the one a download's primary path is taken from.
#[tokio::test]
async fn the_weights_come_first_whatever_the_names() {
    let resolution = resolve(
        &[("mmproj-F16.gguf", 300), ("zeta.Q8_0.gguf", 1_000)],
        "Q8_0",
    )
    .await;

    assert_eq!(paths(&resolution), ["zeta.Q8_0.gguf", "mmproj-F16.gguf"]);
    assert_eq!(resolution.files[0].role, GgufFileRole::Weights);
    assert_eq!(resolution.files[1].role, GgufFileRole::Projector);
    assert_eq!(
        resolution.projector().map(|f| f.path.as_str()),
        Some("mmproj-F16.gguf")
    );
}

#[tokio::test]
async fn one_weights_file_and_a_projector_are_one_unsharded_model() {
    let resolution = resolve(
        &[("mmproj-F16.gguf", 300), ("zeta.Q8_0.gguf", 1_000)],
        "Q8_0",
    )
    .await;

    assert!(!resolution.is_sharded);
    assert_eq!(resolution.shard_count(), 1);
    assert_eq!(resolution.file_count(), 2);
    assert_eq!(resolution.total_size(), 1_300);
}

#[tokio::test]
async fn three_shards_and_a_projector_are_three_shards() {
    let mut files = THREE_SHARDS.to_vec();
    files.push(("mmproj-F16.gguf", 300));

    let resolution = resolve(&files, "Q8_0").await;

    assert!(resolution.is_sharded);
    assert_eq!(resolution.shard_count(), 3);
    assert_eq!(resolution.file_count(), 4);
    assert_eq!(
        paths(&resolution),
        [
            "zeta.Q8_0-00001-of-00003.gguf",
            "zeta.Q8_0-00002-of-00003.gguf",
            "zeta.Q8_0-00003-of-00003.gguf",
            "mmproj-F16.gguf"
        ]
    );
    assert_eq!(resolution.total_size(), 2_800);
}

#[tokio::test]
async fn a_repository_without_projectors_resolves_to_its_weights() {
    let one = resolve(&[("zeta.Q8_0.gguf", 1_000)], "Q8_0").await;
    let three = resolve(&THREE_SHARDS, "Q8_0").await;

    assert_eq!(paths(&one), ["zeta.Q8_0.gguf"]);
    assert_eq!(one.projector(), None);
    assert!(!one.is_sharded);
    assert_eq!(three.projector(), None);
    assert!(three.is_sharded);
    assert_eq!(three.shard_count(), 3);
}

#[tokio::test]
async fn each_file_keeps_its_size_and_sha256() {
    let resolution = resolve(
        &[("mmproj-F16.gguf", 300), ("zeta.Q8_0.gguf", 1_000)],
        "Q8_0",
    )
    .await;

    let weights = &resolution.files[0];
    let projector = &resolution.files[1];
    assert_eq!(weights.size, 1_000);
    assert_eq!(weights.sha256, stand_in_sha256("zeta.Q8_0.gguf"));
    assert_eq!(projector.size, 300);
    assert_eq!(projector.sha256, stand_in_sha256("mmproj-F16.gguf"));
}

/// The pre-split shape: the projector of the same quantization was the
/// group's second "shard". It is the group's projector now.
#[tokio::test]
async fn a_projector_of_the_same_quantization_is_the_projector_not_a_shard() {
    let resolution = resolve(
        &[("X.Q8_0.gguf", 8_000), ("X.mmproj-Q8_0.gguf", 600)],
        "Q8_0",
    )
    .await;

    assert_eq!(paths(&resolution), ["X.Q8_0.gguf", "X.mmproj-Q8_0.gguf"]);
    assert_eq!(resolution.shard_count(), 1);
    assert!(!resolution.is_sharded);
    assert_eq!(resolution.files[1].role, GgufFileRole::Projector);
}

// ── Which projector ──────────────────────────────────────────────────────

/// The largest file whose head says projector is fetched, whatever its
/// name or the variant's; of two the same size, the first by label.
#[tokio::test]
async fn the_largest_projector_is_fetched_with_every_variant() {
    let weights = ("zeta.Q8_0.gguf", 1_000);
    let chosen = |projectors: &[(&'static str, u64)]| {
        let mut files = vec![weights];
        files.extend_from_slice(projectors);
        async move {
            let resolution = resolve(&files, "Q8_0").await;
            resolution.projector().map(|f| f.path.clone())
        }
    };

    let larger = chosen(&[("mmproj-F16.gguf", 3), ("zeta.mmproj-Q8_0.gguf", 2)]).await;
    let tied = chosen(&[("mmproj-F16.gguf", 3), ("mmproj-BF16.gguf", 3)]).await;

    assert_eq!(larger.as_deref(), Some("mmproj-F16.gguf"));
    assert_eq!(tied.as_deref(), Some("mmproj-BF16.gguf"));
}

// ── What is not a download ───────────────────────────────────────────────

/// A projector is a variant of its own, which the selector never takes as a
/// model.
#[tokio::test]
async fn a_repository_of_only_projectors_offers_no_model() {
    let files = [("mmproj-F16.gguf", 300), ("mmproj-Q8_0.gguf", 200)];

    let available = resolver(&files).list_available(REPO).await.unwrap();
    let selector = selector(&files);
    let auto = selector
        .select(REPO, None, Some(u64::MAX))
        .await
        .unwrap_err()
        .to_string();
    let asked = selector
        .select(REPO, Some("F16"), None)
        .await
        .unwrap_err()
        .to_string();

    assert_eq!(available.variants.len(), 2);
    assert!(auto.contains("only draft or helper files"), "{auto}");
    assert!(
        asked.contains("mmproj-F16 is a projector, not a model"),
        "{asked}"
    );
}

#[tokio::test]
async fn a_quantization_the_repository_lacks_fails_to_resolve() {
    let refused = resolver(&[("zeta.Q8_0.gguf", 1_000)])
        .resolve(REPO, "Q4_K_M")
        .await;

    assert!(matches!(
        refused,
        Err(DownloadError::ResolutionFailed { .. })
    ));
}

// ── An image model's companions ──────────────────────────────────────────

const FLUX_REPO: &str = "leejet/FLUX.1-schnell-gguf";

/// A Flux.1 repository's download is its weights and then its three
/// companions, each from its own repository and named by its role, in the
/// group's size; the weights are still one unsharded file.
#[tokio::test]
async fn an_image_models_companions_follow_its_weights_from_their_own_repositories() {
    let hub = image_hub(
        FLUX_REPO,
        ImageFamily::Flux1,
        &[("flux1-schnell-q8_0.gguf", 1_000)],
        10,
    );
    let resolver = HfQuantizationResolver::new(Arc::new(hub), Arc::new(ImageHeadParser));

    let resolution = resolver.resolve(FLUX_REPO, "Q8_0").await.unwrap();

    let files: Vec<_> = resolution
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.repo.as_str(), f.component))
        .collect();
    assert_eq!(
        files,
        [
            ("flux1-schnell-q8_0.gguf", FLUX_REPO, None),
            (
                "ae.safetensors",
                "unsloth/FLUX.1-schnell",
                Some(ComponentRole::Vae)
            ),
            (
                "clip_l.safetensors",
                "comfyanonymous/flux_text_encoders",
                Some(ComponentRole::ClipL)
            ),
            (
                "t5xxl_fp16.safetensors",
                "comfyanonymous/flux_text_encoders",
                Some(ComponentRole::T5xxl)
            ),
        ]
    );
    assert_eq!(
        resolution.files[1].sha256,
        stand_in_sha256("ae.safetensors")
    );
    assert_eq!(resolution.total_size(), 1_030);
    assert_eq!(resolution.shard_count(), 1);
    assert!(!resolution.is_sharded);
    assert_eq!(resolution.components().count(), 3);
}

/// A projector, when an image repository has one, stays between the
/// weights and the companions.
#[tokio::test]
async fn the_companions_come_after_the_projector() {
    let hub = image_hub(
        "leejet/Qwen-Image-2.1-GGUF",
        ImageFamily::QwenImage21,
        &[("qwen_image_2.1-Q8_0.gguf", 1_000), ("mmproj-F16.gguf", 5)],
        10,
    );
    let resolver = HfQuantizationResolver::new(Arc::new(hub), Arc::new(ImageHeadParser));

    let resolution = resolver
        .resolve("leejet/Qwen-Image-2.1-GGUF", "Q8_0")
        .await
        .unwrap();

    assert_eq!(
        paths(&resolution),
        [
            "qwen_image_2.1-Q8_0.gguf",
            "mmproj-F16.gguf",
            "vae/qwen_image_2.1_vae_bf16.safetensors",
            "Qwen3VL-8B-Instruct-Q8_0.gguf",
        ]
    );
}

/// A Z-Image Turbo repository's download is its weights, then the Flux.1
/// VAE and Qwen3 4B, each from its own repository.
#[tokio::test]
async fn a_z_image_download_brings_the_flux_vae_and_qwen3_4b() {
    const REPO: &str = "leejet/Z-Image-Turbo-GGUF";
    let hub = image_hub(
        REPO,
        ImageFamily::ZImage,
        &[
            ("z_image_turbo-Q4_0.gguf", 600),
            ("z_image_turbo-Q8_0.gguf", 1_000),
        ],
        10,
    );
    let resolver = HfQuantizationResolver::new(Arc::new(hub), Arc::new(ImageHeadParser));

    let resolution = resolver.resolve(REPO, "Q8_0").await.unwrap();

    let files: Vec<_> = resolution
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.repo.as_str(), f.component))
        .collect();
    assert_eq!(
        files,
        [
            ("z_image_turbo-Q8_0.gguf", REPO, None),
            (
                "ae.safetensors",
                "unsloth/FLUX.1-schnell",
                Some(ComponentRole::Vae)
            ),
            (
                "Qwen3-4B-Instruct-2507-Q8_0.gguf",
                "unsloth/Qwen3-4B-Instruct-2507-GGUF",
                Some(ComponentRole::Llm)
            ),
        ]
    );
    assert_eq!(resolution.total_size(), 1_020);
    assert_eq!(resolution.components().count(), 2);
}

/// A FLUX.3 Image Klein repository's download is its weights, then the
/// FLUX.2 VAE and Qwen3-VL 4B, each from its own repository.
#[tokio::test]
async fn a_flux3_klein_download_brings_the_flux2_vae_and_qwen3_vl_4b() {
    const REPO: &str = "leejet/flux-3-image-klein-GGUF";
    let hub = image_hub(
        REPO,
        ImageFamily::Flux3Klein,
        &[
            ("flux3-image-klein-Q4_K.gguf", 600),
            ("flux3-image-klein-Q8_0.gguf", 1_000),
        ],
        10,
    );
    let resolver = HfQuantizationResolver::new(Arc::new(hub), Arc::new(ImageHeadParser));

    let resolution = resolver.resolve(REPO, "Q8_0").await.unwrap();

    let files: Vec<_> = resolution
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.repo.as_str(), f.component))
        .collect();
    assert_eq!(
        files,
        [
            ("flux3-image-klein-Q8_0.gguf", REPO, None),
            (
                "split_files/vae/flux2-vae.safetensors",
                "unsloth/FLUX.2-VAE",
                Some(ComponentRole::Vae)
            ),
            (
                "Qwen3VL-4B-Instruct-Q8_0.gguf",
                "Qwen/Qwen3-VL-4B-Instruct-GGUF",
                Some(ComponentRole::Llm)
            ),
        ]
    );
    assert_eq!(resolution.total_size(), 1_020);
    assert_eq!(resolution.components().count(), 2);
}

/// A FLUX.2 klein repository's download is its weights, then the FLUX.2
/// VAE and Qwen3 4B, each from its own repository.
#[tokio::test]
async fn a_flux2_klein_download_brings_the_flux2_vae_and_qwen3_4b() {
    const REPO: &str = "leejet/FLUX.2-klein-4B-GGUF";
    let hub = image_hub(
        REPO,
        ImageFamily::Flux2Klein,
        &[
            ("flux-2-klein-4b-Q4_0.gguf", 600),
            ("flux-2-klein-4b-Q8_0.gguf", 1_000),
        ],
        10,
    );
    let resolver = HfQuantizationResolver::new(Arc::new(hub), Arc::new(ImageHeadParser));

    let resolution = resolver.resolve(REPO, "Q8_0").await.unwrap();

    let files: Vec<_> = resolution
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.repo.as_str(), f.component))
        .collect();
    assert_eq!(
        files,
        [
            ("flux-2-klein-4b-Q8_0.gguf", REPO, None),
            (
                "split_files/vae/flux2-vae.safetensors",
                "unsloth/FLUX.2-VAE",
                Some(ComponentRole::Vae)
            ),
            (
                "Qwen3-4B-Q8_0.gguf",
                "unsloth/Qwen3-4B-GGUF",
                Some(ComponentRole::Llm)
            ),
        ]
    );
    assert_eq!(resolution.total_size(), 1_020);
    assert_eq!(resolution.components().count(), 2);
}

/// Each file is at the commit of the repository it is fetched from: an
/// image model's weights at their own repository's, each companion at its
/// own repository's, as the snapshot each came from gave it. The tags are
/// the download's own repository's, from the same answer.
#[tokio::test]
async fn each_file_is_at_its_own_repositorys_commit_and_the_tags_come_along() {
    let mut info = gglib_core::ports::huggingface::fake_hub::repo_info(FLUX_REPO);
    info.tags = vec!["text-to-image".to_owned(), "gguf".to_owned()];
    let hub = image_hub(
        FLUX_REPO,
        ImageFamily::Flux1,
        &[("flux1-schnell-q8_0.gguf", 1_000)],
        10,
    )
    .with_info(info);
    let resolver = HfQuantizationResolver::new(Arc::new(hub), Arc::new(ImageHeadParser));

    let resolution = resolver.resolve(FLUX_REPO, "Q8_0").await.unwrap();

    let commits: Vec<_> = resolution
        .files
        .iter()
        .map(|f| (f.repo.as_str(), f.commit.clone()))
        .collect();
    let expected: Vec<_> = [
        FLUX_REPO,
        "unsloth/FLUX.1-schnell",
        "comfyanonymous/flux_text_encoders",
        "comfyanonymous/flux_text_encoders",
    ]
    .into_iter()
    .map(|repo| (repo, commit_of(repo)))
    .collect();
    assert_eq!(commits, expected);
    assert_eq!(resolution.commit(), commit_of(FLUX_REPO));
    assert_eq!(resolution.tags, ["text-to-image", "gguf"]);
}

/// A chat model's head names no family: its download is what it always
/// was. The head of its first weights file is asked twice, at the commit
/// the repository was resolved at: for its role, as the repository's
/// projector is looked for, and for its family.
#[tokio::test]
async fn a_chat_models_download_has_no_family_and_no_companion() {
    let hub = Arc::new(repo_hub(REPO, &THREE_SHARDS));
    let resolver = HfQuantizationResolver::new(Arc::clone(&hub) as _, Arc::new(ImageHeadParser));

    let resolution = resolver.resolve(REPO, "Q8_0").await.unwrap();

    assert_eq!(resolution.components().count(), 0);
    assert_eq!(resolution.files.len(), 3);
    let first = (
        REPO.to_string(),
        "zeta.Q8_0-00001-of-00003.gguf".to_string(),
        commit_of(REPO),
    );
    let asked: Vec<_> = hub
        .heads_asked
        .lock()
        .unwrap()
        .iter()
        .map(|(repo, path, revision, _)| (repo.clone(), path.clone(), revision.clone()))
        .collect();
    assert_eq!(asked, [first.clone(), first]);
}

/// A resolver of the repository's own files, as an upgrade and a forced
/// update use, brings the projector and no image companion.
#[tokio::test]
async fn an_own_files_resolver_brings_the_projector_and_no_companion() {
    let hub = Arc::new(image_hub(
        FLUX_REPO,
        ImageFamily::Flux1,
        &[("flux1-schnell-q8_0.gguf", 1_000), ("mmproj-F16.gguf", 30)],
        10,
    ));
    let resolver =
        HfQuantizationResolver::new(Arc::clone(&hub) as _, Arc::new(ImageHeadParser)).own_files();

    let resolution = resolver.resolve(FLUX_REPO, "Q8_0").await.unwrap();

    assert_eq!(
        paths(&resolution),
        ["flux1-schnell-q8_0.gguf", "mmproj-F16.gguf"]
    );
    assert_eq!(resolution.components().count(), 0);
}

// ── The quantizations on offer ───────────────────────────────────────────

#[tokio::test]
async fn the_available_variants_are_every_gguf_by_its_label() {
    let available = resolver(&[
        ("zeta.Q8_0.gguf", 8_000),
        ("zeta.Q4_K_M.gguf", 4_000),
        ("mmproj-F16.gguf", 300),
        ("mmproj-BF16.gguf", 300),
    ])
    .list_available(REPO)
    .await
    .unwrap();

    let labels: Vec<&str> = available
        .variants
        .iter()
        .map(|v| v.label.as_str())
        .collect();
    assert_eq!(labels, ["Q4_K_M", "Q8_0", "mmproj-BF16", "mmproj-F16"]);
    assert_eq!(available.commit, commit_of(REPO));
}

/// One model and two projectors is still "one option": the automatic pick
/// takes it, and does not ask the user to choose between the weights and a
/// projector's `F16`.
#[tokio::test]
async fn the_single_model_pick_ignores_projectors() {
    let selector = selector(&[
        ("zeta.IQ2_XXS.gguf", 2_000),
        ("mmproj-F16.gguf", 300),
        ("mmproj-BF16.gguf", 300),
    ]);

    let label = selector.select(REPO, None, Some(u64::MAX)).await.unwrap();

    assert_eq!(label, "zeta.IQ2_XXS");
}
