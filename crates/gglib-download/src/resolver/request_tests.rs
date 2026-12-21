//! Tests for the variant a request names where several labels hold it: the
//! one model among them, its role read from its head.

use std::sync::Arc;

use super::*;
use gglib_core::ports::huggingface::fake_hub::FakeHub;

use crate::test_hub::{ImageHeadParser, repo_hub};

const REPO: &str = "owner/zeta-GGUF";

/// A model, a second size of it, and a draft labelled by its whole file
/// name, which holds the model's quant as a token.
const MODEL_AND_DRAFT: [(&str, u64); 3] = [
    ("Q8_0.gguf", 8_000),
    ("UD-Q4_K_M.gguf", 4_000),
    ("dflash-zeta-Q4_K_M.gguf", 500),
];

/// A repository of `files`: each variant's role is read from its head.
fn hub(files: &[(&str, u64)]) -> Arc<FakeHub> {
    Arc::new(repo_hub(REPO, files))
}

fn resolver(hub: &Arc<FakeHub>) -> HfQuantizationResolver {
    HfQuantizationResolver::new(Arc::clone(hub) as _, Arc::new(ImageHeadParser))
}

/// How many times the head of the file at `path` was asked of `hub`.
fn heads_of(hub: &FakeHub, path: &str) -> usize {
    hub.heads_asked
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, asked, _, _)| asked == path)
        .count()
}

#[tokio::test]
async fn a_request_a_model_and_a_draft_both_hold_names_the_model() {
    let hub = hub(&MODEL_AND_DRAFT);

    let resolution = resolver(&hub).resolve(REPO, "Q4_K_M").await.unwrap();

    assert_eq!(resolution.label, "UD-Q4_K_M");
    let paths: Vec<&str> = resolution.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["UD-Q4_K_M.gguf"]);
}

/// The draft's head is read once by every resolution, as the repository's
/// projector is looked for; a request that names one variant reads it no
/// more, and one that several labels hold reads it once more, for its role.
#[tokio::test]
async fn a_request_that_names_one_variant_reads_no_role() {
    let draft = "dflash-zeta-Q4_K_M.gguf";
    let reads = |request: &'static str| async move {
        let hub = hub(&MODEL_AND_DRAFT);
        let resolution = resolver(&hub).resolve(REPO, request).await.unwrap();
        (resolution.label, heads_of(&hub, draft))
    };

    assert_eq!(reads("UD-Q4_K_M").await, ("UD-Q4_K_M".to_owned(), 1));
    assert_eq!(reads("UD").await, ("UD-Q4_K_M".to_owned(), 1));
    assert_eq!(reads("q8_0").await, ("Q8_0".to_owned(), 1));
    assert_eq!(reads("Q4_K_M").await, ("UD-Q4_K_M".to_owned(), 2));
}

#[tokio::test]
async fn a_rate_limited_role_read_is_the_limit_not_an_ambiguity() {
    let hub = Arc::new(repo_hub(REPO, &MODEL_AND_DRAFT).heads_limited());

    let refused = resolver(&hub).resolve(REPO, "Q4_K_M").await;

    assert!(
        matches!(refused, Err(DownloadError::HubLimited { .. })),
        "got {refused:?}"
    );
}

/// An upgrade asks for the label the model was stored with: when a sibling
/// holds it as a token (`UD-Q4_K_M`), the model's own variant is resolved.
#[tokio::test]
async fn a_stored_label_resolves_its_own_variant_beside_a_sibling_holding_its_token() {
    let hub = hub(&[("zeta.Q4_K_M.gguf", 4_000), ("zeta.UD-Q4_K_M.gguf", 4_100)]);

    let resolution = resolver(&hub).resolve(REPO, "Q4_K_M").await.unwrap();

    assert_eq!(resolution.label, "Q4_K_M");
    let paths: Vec<&str> = resolution.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["zeta.Q4_K_M.gguf"]);
}
