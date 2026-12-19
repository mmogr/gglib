//! Tests for what a resolve asks of the Hub: its repository once, every
//! companion repository once, and a chosen file with no SHA-256 refused.

use std::sync::Arc;

use gglib_core::domain::ImageFamily;
use gglib_core::ports::huggingface::fake_hub::{
    FakeHub, hub_file, stand_in_sha256, undigested_file,
};

use super::*;
use crate::test_hub::{ImageHeadParser, image_hub, repo_hub};

const REPO: &str = "owner/zeta-GGUF";
const FLUX_REPO: &str = "leejet/FLUX.1-schnell-gguf";

fn resolver(hub: &Arc<FakeHub>) -> HfQuantizationResolver {
    HfQuantizationResolver::new(Arc::clone(hub) as _, Arc::new(ImageHeadParser))
}

/// A model in two sizes, a draft of it, and a projector.
const MODEL_DRAFT_AND_PROJECTOR: [(&str, u64); 4] = [
    ("zeta.Q8_0.gguf", 8_000),
    ("zeta.Q4_K_M.gguf", 4_000),
    ("dflash-zeta-Q4_K_M.gguf", 500),
    ("mmproj-F16.gguf", 300),
];

/// A resolve asks for the repository once, though it matches the label,
/// reads the variants' heads for the projector and builds the group.
#[tokio::test]
async fn a_resolve_asks_for_the_repository_once() {
    let hub = Arc::new(repo_hub(REPO, &MODEL_DRAFT_AND_PROJECTOR));

    let resolution = resolver(&hub).resolve(REPO, "Q4_K_M").await.unwrap();

    assert_eq!(resolution.label, "Q4_K_M");
    assert_eq!(
        resolution.projector().and_then(|p| p.oid.as_deref()),
        Some(stand_in_sha256("mmproj-F16.gguf").as_str()),
        "the projector comes with its SHA-256"
    );
    assert_eq!(hub.snapshots_of(REPO), 1);
}

/// An image model's resolve asks for its repository once and for each
/// companion repository once: Flux.1's two text encoders share one.
#[tokio::test]
async fn an_image_resolve_asks_for_each_repository_once() {
    let hub = Arc::new(image_hub(
        FLUX_REPO,
        ImageFamily::Flux1,
        &[("flux1-schnell-q8_0.gguf", 1_000)],
        10,
    ));

    let resolution = resolver(&hub).resolve(FLUX_REPO, "Q8_0").await.unwrap();

    assert_eq!(resolution.components().count(), 3);
    let asked = hub.snapshots_asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        [
            FLUX_REPO,
            "unsloth/FLUX.1-schnell",
            "comfyanonymous/flux_text_encoders"
        ]
    );
}

/// The sentence a file with no SHA-256 is refused with.
fn no_digest(path: &str, repo: &str) -> String {
    format!(
        "Resolution failed: {path} in {repo} has no SHA-256 on Hugging Face, so its bytes \
         could not be checked. It is not downloaded."
    )
}

/// Weights the Hub gives no SHA-256 for are refused, by name, before
/// anything is queued.
#[tokio::test]
async fn weights_with_no_sha256_are_refused() {
    let hub = Arc::new(FakeHub::repo(
        REPO,
        vec![
            hub_file("zeta.Q8_0-00001-of-00002.gguf", 10, "a"),
            undigested_file("zeta.Q8_0-00002-of-00002.gguf", 10),
        ],
    ));

    let refused = resolver(&hub).resolve(REPO, "Q8_0").await.unwrap_err();

    assert_eq!(
        refused.to_string(),
        no_digest("zeta.Q8_0-00002-of-00002.gguf", REPO)
    );
}

/// A projector the Hub gives no SHA-256 for refuses the model's download,
/// though its weights have theirs.
#[tokio::test]
async fn a_projector_with_no_sha256_is_refused() {
    let mut hub = repo_hub(REPO, &[("zeta.Q8_0.gguf", 1_000), ("mmproj-F16.gguf", 300)]);
    hub.repo_mut(REPO).files[1].sha256 = None;
    let hub = Arc::new(hub);

    let refused = resolver(&hub).resolve(REPO, "Q8_0").await.unwrap_err();

    assert_eq!(refused.to_string(), no_digest("mmproj-F16.gguf", REPO));
}

/// An image model's companion the Hub gives no SHA-256 for is refused, and
/// named in its own repository.
#[tokio::test]
async fn a_companion_with_no_sha256_is_refused_in_its_own_repository() {
    let mut hub = image_hub(
        FLUX_REPO,
        ImageFamily::Flux1,
        &[("flux1-schnell-q8_0.gguf", 1_000)],
        10,
    );
    let encoders = hub.repo_mut("comfyanonymous/flux_text_encoders");
    let t5 = encoders
        .files
        .iter_mut()
        .find(|file| file.path == "t5xxl_fp16.safetensors")
        .unwrap();
    t5.sha256 = None;
    let hub = Arc::new(hub);

    let refused = resolver(&hub).resolve(FLUX_REPO, "Q8_0").await.unwrap_err();

    assert_eq!(
        refused.to_string(),
        no_digest(
            "t5xxl_fp16.safetensors",
            "comfyanonymous/flux_text_encoders"
        )
    );
}

/// A file the Hub gives no SHA-256 for is refused only when it is chosen: a
/// README, and a variant not asked for, are not.
#[tokio::test]
async fn a_file_not_chosen_needs_no_sha256() {
    let hub = Arc::new(FakeHub::repo(
        REPO,
        vec![
            hub_file("zeta.Q8_0.gguf", 1_000, "w"),
            undigested_file("zeta.Q4_0.gguf", 600),
            undigested_file("README.md", 10),
        ],
    ));

    let resolution = resolver(&hub).resolve(REPO, "Q8_0").await.unwrap();

    assert_eq!(resolution.files.len(), 1);
}
