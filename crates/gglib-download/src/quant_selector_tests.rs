//! Tests for [`super::QuantizationSelector`].

use std::sync::Arc;

use async_trait::async_trait;
use gglib_core::domain::FileType;
use gglib_core::download::{DownloadError, GgufFileRole, HeadFacts, VariantReader};
use gglib_core::ports::{
    GgufMetadata, HeadMetadata, HfQuantInfo, Listing, QuantizationResolver, Resolution,
};

use super::QuantizationSelector;
use crate::variant_reader::{HubReader, VariantSource};

const GB: u64 = 1_000_000_000;

/// A repository's variants: each a label, a size, the role its header gives,
/// and the type it states.
#[derive(Clone)]
struct Repo(Vec<(&'static str, u64, GgufFileRole, FileType)>);

impl Repo {
    /// Weights variants of `labels`, each `Q8_0` and a byte in size.
    fn of(labels: &[&'static str]) -> Self {
        Self(
            labels
                .iter()
                .map(|label| (*label, 1, GgufFileRole::Weights, FileType(7)))
                .collect(),
        )
    }
}

#[async_trait]
impl QuantizationResolver for Repo {
    async fn resolve(&self, _repo_id: &str, _label: &str) -> Result<Resolution, DownloadError> {
        unimplemented!("not needed for selection tests")
    }

    /// The listing gives no role: the pick and a request read it.
    async fn list_available(&self, _repo_id: &str) -> Result<Listing, DownloadError> {
        Ok(Listing {
            commit: "listed".to_owned(),
            variants: self
                .0
                .iter()
                .map(|(label, size, _, _)| HfQuantInfo {
                    label: (*label).to_owned(),
                    role: None,
                    file_paths: vec![format!("model-{label}.gguf")],
                    total_size: *size,
                })
                .collect(),
        })
    }

    async fn role_of(
        &self,
        _repo_id: &str,
        _revision: &str,
        variant: &HfQuantInfo,
    ) -> Result<GgufFileRole, DownloadError> {
        Ok(self
            .0
            .iter()
            .find(|(label, ..)| *label == variant.label)
            .map(|(_, _, role, _)| *role)
            .unwrap_or_default())
    }
}

/// Each variant's whole header in its head, read as an image model's, so
/// its fit is its size against the budget's usable share.
impl VariantSource for Repo {
    fn reader<'a>(
        &'a self,
        _repo_id: &'a str,
        _revision: &'a str,
        _variants: &[HfQuantInfo],
    ) -> Box<dyn HubReader + 'a> {
        Box::new(self.clone())
    }
}

/// Nothing it holds is read from the Hub.
impl HubReader for Repo {
    fn limited(&self) -> Option<DownloadError> {
        None
    }
}

#[async_trait]
impl VariantReader for Repo {
    async fn head(&self, index: usize) -> Option<HeadFacts> {
        let metadata = self.header(index).await?;
        Some(HeadFacts {
            head: HeadMetadata {
                role: Some(metadata.role),
                metadata,
                complete: true,
                ..HeadMetadata::default()
            },
            image: true,
        })
    }

    async fn header(&self, index: usize) -> Option<GgufMetadata> {
        let (_, _, role, file_type) = *self.0.get(index)?;
        Some(GgufMetadata {
            role,
            file_type: Some(file_type),
            ..GgufMetadata::default()
        })
    }
}

async fn select(repo: Repo, request: Option<&str>, budget: Option<u64>) -> Result<String, String> {
    let repo = Arc::new(repo);
    QuantizationSelector::new(repo.clone(), repo)
        .select("test/model", request, budget)
        .await
        .map_err(|refused| refused.to_string())
}

#[tokio::test]
async fn a_request_names_its_label_ignoring_case_or_as_a_token() {
    let labels = ["Q4_K_M", "Q8_0", "UD-Q4_K_XL", "Q3_K_P"];
    assert_eq!(
        select(Repo::of(&labels), Some("q8_0"), None).await,
        Ok("Q8_0".into())
    );
    assert_eq!(
        select(Repo::of(&labels), Some("Q4_K_XL"), None).await,
        Ok("UD-Q4_K_XL".into())
    );
    assert_eq!(
        select(Repo::of(&labels), Some("Q3_K_P"), None).await,
        Ok("Q3_K_P".into())
    );
}

#[tokio::test]
async fn a_request_that_names_no_single_label_is_refused_with_the_labels() {
    let refused = select(Repo::of(&["Q8_0", "Q4_K_M"]), Some("Q5_K_M"), None)
        .await
        .unwrap_err();
    assert!(refused.contains("'Q5_K_M'"), "{refused}");
    assert!(refused.contains("Q8_0, Q4_K_M"), "{refused}");

    let refused = select(Repo::of(&["Q4_K_M", "Q4_K_S"]), Some("Q4"), None)
        .await
        .unwrap_err();
    assert!(refused.contains("Q4_K_M, Q4_K_S"), "{refused}");
}

#[tokio::test]
async fn a_draft_asked_for_is_refused() {
    let repo = Repo(vec![
        ("Q4_K_P", 1, GgufFileRole::Weights, FileType(15)),
        ("FastMTP-32K", 1, GgufFileRole::Sidecar, FileType(7)),
    ]);
    let refused = select(repo, Some("FastMTP-32K"), None).await.unwrap_err();
    assert!(
        refused.contains("FastMTP-32K is a draft or helper file"),
        "{refused}"
    );
    assert!(
        refused.contains("gglib can't run draft or helper files"),
        "{refused}"
    );
}

/// The real `HauhauCS` layout, sizes rounded: the largest quantized variant
/// that fits a 32 GB budget's usable share is `Q8_0`; the bigger `BF16`
/// does not fit, and the MTP draft and projector are passed over.
#[tokio::test]
async fn with_none_asked_the_largest_quantized_variant_that_fits_is_taken() {
    let repo = Repo(vec![
        ("mmproj-F16", 1, GgufFileRole::Projector, FileType(1)),
        ("FastMTP-32K", 2 * GB, GgufFileRole::Sidecar, FileType(7)),
        ("Q4_K_P", 17 * GB, GgufFileRole::Weights, FileType(15)),
        ("Q6_K_P", 22 * GB, GgufFileRole::Weights, FileType(18)),
        ("Q8_0", 28 * GB, GgufFileRole::Weights, FileType(7)),
        ("BF16", 54 * GB, GgufFileRole::Weights, FileType(32)),
    ]);
    assert_eq!(
        select(repo.clone(), None, Some(32 * GB)).await,
        Ok("Q8_0".into())
    );
    assert_eq!(
        select(repo.clone(), None, Some(26 * GB)).await,
        Ok("Q6_K_P".into())
    );
    assert_eq!(
        select(repo.clone(), None, Some(8 * GB)).await,
        Ok("Q4_K_P".into()),
        "none fits: the smallest model"
    );
    assert_eq!(
        select(repo, None, None).await,
        Ok("Q4_K_P".into()),
        "no budget: the smallest model"
    );
}

/// The projector a download fetches beside whichever size it takes is
/// counted with each size, as a load counts it: a size that fits only
/// without it is passed over.
#[tokio::test]
async fn with_none_asked_each_size_is_judged_with_its_projector() {
    let repo = |projector| {
        Repo(vec![
            (
                "mmproj-F16",
                projector,
                GgufFileRole::Projector,
                FileType(1),
            ),
            ("Q6_K_P", 22 * GB, GgufFileRole::Weights, FileType(18)),
            ("Q8_0", 28 * GB, GgufFileRole::Weights, FileType(7)),
        ])
    };
    assert_eq!(
        select(repo(1), None, Some(32 * GB)).await,
        Ok("Q8_0".into())
    );
    assert_eq!(
        select(repo(2 * GB), None, Some(32 * GB)).await,
        Ok("Q6_K_P".into())
    );
}

#[tokio::test]
async fn with_none_asked_a_repository_of_drafts_alone_is_refused() {
    let repo = Repo(vec![("mtp-Q8_0", 1, GgufFileRole::Sidecar, FileType(7))]);
    let refused = select(repo, None, Some(32 * GB)).await.unwrap_err();
    assert_eq!(
        refused,
        "No model in 'test/model', only draft or helper files: \
         gglib can't run draft or helper files on their own"
    );
}

#[tokio::test]
async fn a_repository_with_no_gguf_files_is_not_found() {
    let refused = select(Repo::of(&[]), None, None).await.unwrap_err();
    assert_eq!(
        refused,
        "Not found: No GGUF files available for model 'test/model'"
    );
}

/// A repository whose pick's reads met the Hub's rate limit: its reader
/// reads what [`Repo`]'s does, and says a read met the limit.
struct LimitedRepo(Repo);

impl VariantSource for LimitedRepo {
    fn reader<'a>(
        &'a self,
        _repo_id: &'a str,
        _revision: &'a str,
        _variants: &[HfQuantInfo],
    ) -> Box<dyn HubReader + 'a> {
        Box::new(Self(self.0.clone()))
    }
}

#[async_trait]
impl VariantReader for LimitedRepo {
    async fn head(&self, index: usize) -> Option<HeadFacts> {
        self.0.head(index).await
    }

    async fn header(&self, index: usize) -> Option<GgufMetadata> {
        self.0.header(index).await
    }
}

impl HubReader for LimitedRepo {
    fn limited(&self) -> Option<DownloadError> {
        Some(DownloadError::from_hub(
            gglib_core::ports::HfPortError::RateLimited {
                bucket: gglib_core::hub_limit::HubBucket::Resolvers,
                resets_in: std::time::Duration::from_mins(2),
            },
            |_| unreachable!("a rate limit"),
        ))
    }
}

/// A pick whose reads met the Hub's rate limit is not taken: the selection
/// is the limit, though the reads it had would have named a variant.
#[tokio::test]
async fn a_pick_whose_reads_met_the_rate_limit_is_the_limit() {
    let repo = Repo::of(&["Q4_K_M", "Q8_0"]);
    let selector = QuantizationSelector::new(Arc::new(repo.clone()), Arc::new(LimitedRepo(repo)));

    let picked = selector.select("test/model", None, Some(GB)).await;

    assert!(
        matches!(picked, Err(DownloadError::HubLimited { .. })),
        "got {picked:?}"
    );
}

// ── A request several labels hold ────────────────────────────────────────

/// A resolver of [`Repo`] that keeps the label of each variant whose role
/// is read, and, limited, refuses every such read for the Hub's rate limit.
struct Watched {
    repo: Repo,
    limited: bool,
    roles_read: std::sync::Mutex<Vec<String>>,
}

impl Watched {
    fn new(repo: Repo) -> Self {
        Self {
            repo,
            limited: false,
            roles_read: std::sync::Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl QuantizationResolver for Watched {
    async fn resolve(&self, repo_id: &str, label: &str) -> Result<Resolution, DownloadError> {
        self.repo.resolve(repo_id, label).await
    }

    async fn list_available(&self, repo_id: &str) -> Result<Listing, DownloadError> {
        self.repo.list_available(repo_id).await
    }

    async fn role_of(
        &self,
        repo_id: &str,
        revision: &str,
        variant: &HfQuantInfo,
    ) -> Result<GgufFileRole, DownloadError> {
        self.roles_read.lock().unwrap().push(variant.label.clone());
        if self.limited {
            return Err(DownloadError::from_hub(
                gglib_core::ports::HfPortError::RateLimited {
                    bucket: gglib_core::hub_limit::HubBucket::Resolvers,
                    resets_in: std::time::Duration::from_mins(2),
                },
                |_| unreachable!("a rate limit"),
            ));
        }
        self.repo.role_of(repo_id, revision, variant).await
    }
}

/// The selection `request` makes of `watched`, and the label of each
/// variant whose role it read, in order.
async fn select_watched(
    watched: Watched,
    request: &str,
) -> (Result<String, DownloadError>, Vec<String>) {
    let source = Arc::new(watched.repo.clone());
    let watched = Arc::new(watched);
    let selected = QuantizationSelector::new(watched.clone(), source)
        .select("test/model", Some(request), None)
        .await;
    let read = watched.roles_read.lock().unwrap().clone();
    (selected, read)
}

/// A model, a second size of it, and a draft labelled by its whole file
/// name, which holds the model's quant as a token.
fn model_and_draft() -> Repo {
    Repo(vec![
        ("Q8_0", 1, GgufFileRole::Weights, FileType(7)),
        ("UD-Q4_K_M", 1, GgufFileRole::Weights, FileType(15)),
        ("dflash-X-Q4_K_M", 1, GgufFileRole::Sidecar, FileType(15)),
    ])
}

#[tokio::test]
async fn a_request_a_model_and_a_draft_both_hold_selects_the_model() {
    assert_eq!(
        select(model_and_draft(), Some("Q4_K_M"), None).await,
        Ok("UD-Q4_K_M".into())
    );
}

#[tokio::test]
async fn a_request_two_models_hold_is_refused_with_every_label_that_holds_it() {
    let mut repo = model_and_draft();
    repo.0
        .push(("Thinking-Q4_K_M", 1, GgufFileRole::Weights, FileType(15)));

    let refused = select(repo, Some("Q4_K_M"), None).await.unwrap_err();

    assert_eq!(
        refused,
        "Not found: 'Q4_K_M' names several variants of test/model: \
         Thinking-Q4_K_M, UD-Q4_K_M, dflash-X-Q4_K_M. Ask for one by its label."
    );
}

/// No model among them is not one model: the request names none of them.
#[tokio::test]
async fn a_request_only_drafts_and_helpers_hold_is_refused_with_their_labels() {
    let repo = Repo(vec![
        ("Q8_0", 1, GgufFileRole::Weights, FileType(7)),
        ("dflash-X-Q4_K_M", 1, GgufFileRole::Sidecar, FileType(15)),
        ("eagle-X-Q4_K_M", 1, GgufFileRole::Sidecar, FileType(15)),
    ]);

    let refused = select(repo, Some("Q4_K_M"), None).await.unwrap_err();

    assert_eq!(
        refused,
        "Not found: 'Q4_K_M' names several variants of test/model: \
         dflash-X-Q4_K_M, eagle-X-Q4_K_M. Ask for one by its label."
    );
}

/// A request that names one variant reads only that variant's role, to
/// refuse it if it is no model; one that several labels hold reads the role
/// of each of them first.
#[tokio::test]
async fn a_request_that_names_one_variant_reads_only_its_own_role() {
    let exact = select_watched(Watched::new(model_and_draft()), "q8_0").await;
    let token = select_watched(Watched::new(model_and_draft()), "UD").await;
    let held = select_watched(Watched::new(model_and_draft()), "Q4_K_M").await;

    assert_eq!(exact.0.ok().as_deref(), Some("Q8_0"));
    assert_eq!(exact.1, ["Q8_0"]);
    assert_eq!(token.0.ok().as_deref(), Some("UD-Q4_K_M"));
    assert_eq!(token.1, ["UD-Q4_K_M"]);
    assert_eq!(held.0.ok().as_deref(), Some("UD-Q4_K_M"));
    assert_eq!(held.1, ["UD-Q4_K_M", "dflash-X-Q4_K_M", "UD-Q4_K_M"]);
}

#[tokio::test]
async fn a_rate_limited_role_read_is_the_limit_not_an_ambiguity() {
    let watched = Watched {
        limited: true,
        ..Watched::new(model_and_draft())
    };

    let (selected, read) = select_watched(watched, "Q4_K_M").await;

    assert!(
        matches!(selected, Err(DownloadError::HubLimited { .. })),
        "got {selected:?}"
    );
    assert_eq!(read, ["UD-Q4_K_M"]);
}
