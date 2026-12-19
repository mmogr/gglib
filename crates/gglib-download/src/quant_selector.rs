//! Choosing the variant a download fetches.
//!
//! Centralizes the rules for choosing a repository's variant, so each
//! adapter (GUI, CLI, daemon) asks the same way.
//!
//! # Selection Rules
//!
//! 1. A request names a variant by its label or its file name
//!    ([`requested_variant`]): exactly, ignoring case, else as the one that
//!    holds it as a whole token. Where several hold it, their headers are
//!    read and the one model among them is named; a request that names
//!    none, or several models, or only drafts, helpers and projectors, is
//!    refused with the labels.
//! 2. With no request, the largest quantized variant that fits the memory
//!    budget ([`pick_variant`]): else the largest that fits, else, or with
//!    no budget, the smallest. A repository of drafts and helpers alone is
//!    refused.
//! 3. A variant whose header says it is a draft, a helper or a projector is
//!    never chosen: asked for, it is refused; with none asked, it is passed
//!    over.
//!
//! # Example
//!
//! ```ignore
//! let selector = QuantizationSelector::new(resolver, variants);
//! let selected = selector.select("user/model", Some("Q8_0"), None).await?;
//! // Or for auto-selection against a budget:
//! let selected = selector.select("user/model", None, Some(budget)).await?;
//! ```

use std::sync::Arc;

use gglib_core::download::{
    Contender, DownloadError, FitJudge, MemoryFit, NoWeights, Pick, PickReason, pick_variant,
};
use gglib_core::ports::huggingface::{LabelMismatch, label_refusal, largest_projector};
use gglib_core::ports::{HfQuantInfo, QuantizationResolver};

use crate::resolver::requested_variant;
use crate::variant_reader::VariantSource;

/// Variant selection service.
///
/// Uses a resolver to list the repository's variants and read their roles,
/// and a source of readers for what the pick reads of them.
pub(crate) struct QuantizationSelector {
    resolver: Arc<dyn QuantizationResolver>,
    variants: Arc<dyn VariantSource>,
}

impl QuantizationSelector {
    /// Create a new selector with the given resolver and variant source.
    pub(crate) fn new(
        resolver: Arc<dyn QuantizationResolver>,
        variants: Arc<dyn VariantSource>,
    ) -> Self {
        Self { resolver, variants }
    }

    /// The label of the variant of `repo_id` a download fetches: the one
    /// `requested` names ([`requested_variant`]: where several labels hold
    /// it, the one model among them), or with none the one [`pick_variant`]
    /// takes against `budget_bytes`.
    ///
    /// # Errors
    ///
    /// - the repository has no GGUF files
    /// - the request names no single variant, or names one that is not a
    ///   model
    /// - with no request, the repository holds no model
    /// - [`DownloadError::HubLimited`] when the Hub's rate limit refused a
    ///   head the choice read
    pub(crate) async fn select(
        &self,
        repo_id: &str,
        requested: Option<&str>,
        budget_bytes: Option<u64>,
    ) -> Result<String, DownloadError> {
        let listing = self.resolver.list_available(repo_id).await?;
        let (commit, available) = (listing.commit.as_str(), listing.variants.as_slice());
        let labels: Vec<&str> = available.iter().map(|v| v.label.as_str()).collect();

        if available.is_empty() {
            return Err(DownloadError::resolution_failed(format!(
                "No GGUF files available for model '{repo_id}'"
            )));
        }

        if let Some(request) = requested {
            let label =
                requested_variant(self.resolver.as_ref(), repo_id, commit, available, request)
                    .await?
                    .map_err(|mismatch| {
                        let said = label_refusal(repo_id, request, &labels, &mismatch);
                        match mismatch {
                            LabelMismatch::None => DownloadError::not_found(said),
                            LabelMismatch::Ambiguous(_) => DownloadError::other(said),
                        }
                    })?
                    .label
                    .clone();
            self.refuse_unless_a_model(repo_id, commit, available, &label)
                .await?;
            return Ok(label);
        }

        let pick = pick_among(
            self.variants.as_ref(),
            repo_id,
            commit,
            available,
            budget_bytes,
        )
        .await?
        .map_err(|NoWeights| {
            DownloadError::other(format!("No model in '{repo_id}', {NoWeights}"))
        })?;
        let label = available[pick.index].label.clone();
        log_pick(repo_id, &label, pick, budget_bytes);
        Ok(label)
    }

    /// Refuse the variant labelled `label` among `available`, listed at
    /// `revision`, when its header says it is a draft, a helper or a
    /// projector.
    async fn refuse_unless_a_model(
        &self,
        repo_id: &str,
        revision: &str,
        available: &[HfQuantInfo],
        label: &str,
    ) -> Result<(), DownloadError> {
        let Some(variant) = available.iter().find(|v| v.label == label) else {
            return Ok(());
        };
        let judged = HfQuantInfo {
            role: Some(self.resolver.role_of(repo_id, revision, variant).await?),
            ..variant.clone()
        };
        judged
            .refusal()
            .map_or(Ok(()), |why| Err(DownloadError::other(why)))
    }
}

/// The variant of `repo_id` a download takes among `available` (listed,
/// with the roles their heads say) when none is asked for: [`pick_variant`]
/// over their sizes and roles against `budget_bytes`, each counted with the
/// projector fetched beside it, reading what it needs
/// of each through `source`.
///
/// The one pick a download and the listing's ★ both make
/// ([`crate::download_pick`]).
///
/// # Errors
///
/// [`DownloadError::HubLimited`] when the Hub's rate limit refused a read
/// the pick asked for: a pick made without it is not the pick. The inner
/// result is the pick's own.
pub(crate) async fn pick_among(
    source: &dyn VariantSource,
    repo_id: &str,
    revision: &str,
    available: &[HfQuantInfo],
    budget_bytes: Option<u64>,
) -> Result<Result<Pick, NoWeights>, DownloadError> {
    let contenders: Vec<Contender> = available
        .iter()
        .map(|variant| Contender {
            size: variant.total_size,
            role: variant.role,
        })
        .collect();
    let reader = source.reader(repo_id, revision, available);
    // A download fetches the repository's projector with whichever size it
    // takes, and a load counts it beside the weights. The listing leaves
    // most roles open, so each open one is read from its head (the reader
    // keeps what it reads for the pick), as a download's group reads them.
    let mut roles = available.to_vec();
    if budget_bytes.is_some() {
        for (index, variant) in roles.iter_mut().enumerate() {
            if variant.role.is_none() {
                variant.role = reader.head(index).await.and_then(|head| head.head.role);
            }
        }
    }
    let projector = largest_projector(&roles).map_or(0, |p| p.total_size);
    let judge =
        budget_bytes.map(|budget_bytes| MemoryFit { budget_bytes }.loading().beside(projector));
    let pick = pick_variant(
        &contenders,
        reader.as_ref(),
        judge.as_ref().map(|judge| judge as &dyn FitJudge),
    )
    .await;
    reader.limited().map_or(Ok(pick), Err)
}

/// Say which variant was taken with none asked, and why.
fn log_pick(repo_id: &str, label: &str, pick: Pick, budget_bytes: Option<u64>) {
    match pick.reason {
        PickReason::Quantized(file_type) => tracing::info!(
            repo_id, selected = label, %file_type, budget_bytes,
            "Auto-selected the largest quantized variant that fits"
        ),
        PickReason::LargestFitting(file_type) => tracing::info!(
            repo_id, selected = label, file_type = ?file_type, budget_bytes,
            "No quantized variant fits; auto-selected the largest that does"
        ),
        PickReason::NoneFits => tracing::warn!(
            repo_id,
            selected = label,
            budget_bytes,
            "No variant fits this machine's memory; auto-selected the smallest"
        ),
        PickReason::NoBudget => tracing::warn!(
            repo_id,
            selected = label,
            "This machine's memory could not be read; auto-selected the smallest variant"
        ),
    }
}

#[cfg(test)]
#[path = "quant_selector_tests.rs"]
mod tests;
