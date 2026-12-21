//! The files one download of a model fetches.
//!
//! [`download_group`] is asked by everything that needs that answer: the
//! resolver that queues a download, and a repair. [`largest_projector`] is
//! the projector half of it, for a listing whose variants' roles are read.

use super::client::HfClientPort;
use super::error::HfPortResult;
use super::snapshot::RepoSnapshot;
use super::types::{HfFileInfo, HfQuantInfo};
use super::variant_heads::read_roles;
use crate::download::GgufFileRole;
use crate::ports::GgufParserPort;

/// What a download of one variant of a repository fetches.
#[derive(Debug, Clone)]
pub struct DownloadGroup {
    /// The weights files of the variant, in shard order.
    pub weights: Vec<HfFileInfo>,
    /// The projector fetched with them, when the repository has one.
    pub projector: Option<HfFileInfo>,
}

impl DownloadGroup {
    /// Every file of the group: the weights, then the projector.
    pub fn files(&self) -> impl Iterator<Item = &HfFileInfo> {
        self.weights.iter().chain(&self.projector)
    }
}

/// The files a download of the variant labelled `label` of `snapshot`'s
/// repository fetches, each with its size and SHA-256.
///
/// They are the variant's weights, and the repository's projector
/// ([`repository_projector`]), whose heads are read through `client` with
/// `parser`. Nothing else is asked of the Hub.
///
/// # Errors
///
/// [`super::HfPortError::QuantizationNotFound`] for a label the repository
/// has no variant of, and a rate limit that refused a head.
pub async fn download_group(
    client: &dyn HfClientPort,
    parser: &dyn GgufParserPort,
    snapshot: &RepoSnapshot,
    label: &str,
) -> HfPortResult<DownloadGroup> {
    let weights = snapshot.variant_files(label)?;
    let projector = repository_projector(client, parser, snapshot).await?;
    Ok(DownloadGroup { weights, projector })
}

/// The projector every download of `snapshot`'s repository fetches: the
/// largest of its files whose head, read with `parser`, says it is a
/// projector, with its size and SHA-256. `None` when none does.
///
/// Each variant's first file has its head read at the snapshot's commit,
/// four at once.
///
/// # Errors
///
/// A rate limit that refused a head ([`read_roles`]).
async fn repository_projector(
    client: &dyn HfClientPort,
    parser: &dyn GgufParserPort,
    snapshot: &RepoSnapshot,
) -> HfPortResult<Option<HfFileInfo>> {
    let variants = read_roles(
        client,
        parser,
        snapshot.model_id(),
        &snapshot.commit,
        snapshot.variants(),
    )
    .await?;
    let first = largest_projector(&variants).and_then(|projector| projector.file_paths.first());
    Ok(first.and_then(|path| snapshot.file(path)).cloned())
}

/// The projector a download fetches among `variants`, whose roles are read:
/// the largest whose header says it is a projector, the first by label of
/// two the same size.
#[must_use]
pub fn largest_projector(variants: &[HfQuantInfo]) -> Option<&HfQuantInfo> {
    variants
        .iter()
        .filter(|variant| variant.role == Some(GgufFileRole::Projector))
        .max_by(|a, b| {
            a.total_size
                .cmp(&b.total_size)
                .then_with(|| b.label.cmp(&a.label))
        })
}

#[cfg(test)]
#[path = "download_group_tests.rs"]
mod tests;
