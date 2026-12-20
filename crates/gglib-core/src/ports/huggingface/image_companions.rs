//! What an image model's download brings beside its weights: its family's
//! companions, found before anything is fetched.
//!
//! An image model's GGUF holds no metadata, only its tensor table, and that
//! table ends well inside the first [`SNIFF_HEAD_BYTES`] of the file. So the
//! head of the first weights file is read, its tensor names say the family,
//! and the family's recipe names each companion and where it is fetched
//! from. Each one is found in its repository's snapshot, one asked for each
//! repository, so its size and SHA-256 are known and a download's total
//! covers it.

use super::client::{HfClientPort, SNIFF_HEAD_BYTES};
use super::error::{HfPortError, HfPortResult};
use super::snapshot::RepoSnapshot;
use super::types::HfFileInfo;
use crate::domain::{ComponentRole, ComponentSpec, ImageFamily};
use crate::ports::GgufParserPort;

/// One file an image model draws with beside its weights, as the Hub lists
/// it.
#[derive(Debug, Clone)]
pub struct Companion {
    /// The role it plays.
    pub role: ComponentRole,
    /// The repository it is fetched from.
    pub repo: String,
    /// The commit of that repository it was found at.
    pub commit: String,
    /// The file there, with its size and SHA-256.
    pub file: HfFileInfo,
}

/// The family of the image model whose first weights file is `first_weights`
/// in `model_id` at `revision`, and the companions its recipe draws with.
///
/// `None` for any other model: [`image_family_of`], then [`companions_of`].
///
/// # Errors
///
/// What [`image_family_of`] and [`companions_of`] answer.
pub async fn image_companions(
    client: &dyn HfClientPort,
    parser: &dyn GgufParserPort,
    model_id: &str,
    revision: &str,
    first_weights: &str,
) -> HfPortResult<Option<(ImageFamily, Vec<Companion>)>> {
    let Some(family) = image_family_of(client, parser, model_id, revision, first_weights).await?
    else {
        return Ok(None);
    };
    let companions = companions_of(client, family).await?;
    Ok(Some((family, companions)))
}

/// The family of the image model whose first weights file is `first_weights`
/// in `model_id` at `revision`, from one head read of it; `None` for any
/// other model.
///
/// The head of the file is read and its tensor table sniffed. A chat
/// model's metadata runs past the head, and a head that cannot be read at
/// all is logged: either is `None`, so a download of anything that is not an
/// image model goes on as it always has.
///
/// # Errors
///
/// [`HfPortError::RateLimited`], when the Hub's rate limit refused the read:
/// an image model's download would otherwise go on without its companions.
pub async fn image_family_of(
    client: &dyn HfClientPort,
    parser: &dyn GgufParserPort,
    model_id: &str,
    revision: &str,
    first_weights: &str,
) -> HfPortResult<Option<ImageFamily>> {
    let head = match client
        .read_head(model_id, first_weights, revision, SNIFF_HEAD_BYTES)
        .await
    {
        Ok(head) => head,
        Err(limited @ HfPortError::RateLimited { .. }) => return Err(limited),
        Err(unread) => {
            tracing::warn!(
                model_id,
                path = %first_weights,
                error = %unread,
                "the weights' head could not be read; downloading them as a chat model's"
            );
            return Ok(None);
        }
    };
    Ok(parser
        .tensor_table_of_head(&head)
        .ok()
        .and_then(|table| ImageFamily::sniff(&table)))
}

/// The companions `family`'s recipe draws with, each found in its
/// repository's snapshot.
///
/// So each one's size, SHA-256 and commit are known. Each repository is
/// asked for once, however many companions it holds.
///
/// # Errors
///
/// When a companion the recipe names cannot be found:
/// [`HfPortError::FileNotFound`] naming the companion's repository and path
/// when the repository holds no file there, or what the client answered for
/// the repository.
pub async fn companions_of(
    client: &dyn HfClientPort,
    family: ImageFamily,
) -> HfPortResult<Vec<Companion>> {
    companions_among(client, family.recipe().components).await
}

/// Each of `specs`, a recipe's components, found in its repository's
/// snapshot, as [`companions_of`] finds a whole recipe's.
///
/// # Errors
///
/// What [`companions_of`] answers.
pub async fn companions_among(
    client: &dyn HfClientPort,
    specs: impl IntoIterator<Item = &ComponentSpec> + Send,
) -> HfPortResult<Vec<Companion>> {
    let specs: Vec<&ComponentSpec> = specs.into_iter().collect();
    let mut snapshots: Vec<(&str, RepoSnapshot)> = Vec::new();
    let mut companions = Vec::new();
    for spec in specs {
        let at = if let Some(at) = snapshots.iter().position(|(repo, _)| *repo == spec.repo) {
            at
        } else {
            snapshots.push((spec.repo, client.snapshot(spec.repo).await?));
            snapshots.len() - 1
        };
        let file =
            snapshots[at]
                .1
                .file(spec.path)
                .cloned()
                .ok_or_else(|| HfPortError::FileNotFound {
                    model_id: spec.repo.to_owned(),
                    path: spec.path.to_owned(),
                })?;
        companions.push(Companion {
            role: spec.role,
            repo: spec.repo.to_owned(),
            commit: snapshots[at].1.commit.clone(),
            file,
        });
    }
    Ok(companions)
}

#[cfg(test)]
#[path = "image_companions_tests.rs"]
mod tests;
