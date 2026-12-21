//! Bringing a model the library holds to what its repository holds now.
//!
//! An update is asked for by the model's id, or by downloading again a
//! variant the library has. Either way it is a download like any other that
//! is registered in the model's own row. Here is which model a download is,
//! which variant a model is, and what stops an update before anything is
//! fetched.

use std::sync::Arc;

use gglib_core::domain::LibraryModel;
use gglib_core::download::{DownloadError, DownloadId};
use gglib_core::ports::huggingface::hub_model_key;
use gglib_core::ports::{HfClientPort, HfPortError, HfQuantInfo, RepoSnapshot};
use gglib_core::services::UpdateCheckError;

use super::DownloadManagerImpl;
use crate::cached_hub::CachedHub;
use crate::queue::Upgrade;
use crate::resolver::HfQuantizationResolver;

impl DownloadManagerImpl {
    /// A resolver whose answers from the Hub are kept while it lives, and the
    /// Hub it asks: a repository's snapshot and each file's head are read
    /// once for one request.
    pub(super) fn one_request(&self) -> (Arc<dyn HfClientPort>, Arc<HfQuantizationResolver>) {
        let hub: Arc<dyn HfClientPort> = Arc::new(CachedHub::new(Arc::clone(&self.hf_client)));
        let resolver = HfQuantizationResolver::new(Arc::clone(&hub), Arc::clone(&self.gguf_parser));
        (hub, Arc::new(resolver))
    }

    /// Every model in the library with its records.
    pub(super) async fn library(&self) -> Result<Vec<LibraryModel>, DownloadError> {
        self.model_registrar
            .library()
            .await
            .map_err(|e| DownloadError::other(format!("The library could not be read: {e}")))
    }

    /// Queue the download that brings model `model_id`'s files to what its
    /// repository holds now, and answer its ID.
    ///
    /// The variant is the one the model is of
    /// ([`RepoSnapshot::stored_variant`]): no label is read as a request, so
    /// no other variant ever takes its place.
    ///
    /// This queues and does not start the runner: `queue_upgrade`, the
    /// port's way in, does both.
    pub async fn queue_upgrade_download(&self, model_id: i64) -> Result<DownloadId, DownloadError> {
        let library = self.library().await?;
        let held = library
            .iter()
            .find(|entry| entry.model.id == model_id)
            .ok_or_else(|| DownloadError::not_found(format!("No model has the ID {model_id}")))?;
        let model = &held.model;
        let (Some(repo_id), Some(label)) = (&model.hf_repo_id, &model.variant_label) else {
            let name = model.name.clone();
            let said = UpdateCheckError::NotFromHub { name }.to_string();
            return Err(DownloadError::conflict(said));
        };

        let (_, resolver) = self.one_request();
        let snapshot = resolver.snapshot(repo_id).await?;
        let variant = snapshot
            .stored_variant(held.first_weights(), label)
            .map_err(|gone| match gone {
                HfPortError::QuantizationNotFound { .. } => {
                    DownloadError::not_found(UpdateCheckError::Hub(gone).to_string())
                }
                other => other.into(),
            })?;
        let (id, position) = self
            .queue_update(&resolver, repo_id, &snapshot, &variant, held, &library)
            .await?;
        if position.is_none() {
            return Err(DownloadError::already_queued(id.to_string()));
        }
        Ok(id)
    }

    /// Queue `variant` of `repo_id` as the update of `held`, and answer its
    /// ID and its position; no position when that download is in flight
    /// already.
    ///
    /// # Errors
    ///
    /// A conflict when the files are another model's in `library` by now,
    /// before anything is fetched: registering them in this row would leave
    /// two models with the same files.
    pub(super) async fn queue_update(
        &self,
        resolver: &HfQuantizationResolver,
        repo_id: &str,
        snapshot: &RepoSnapshot,
        variant: &HfQuantInfo,
        held: &LibraryModel,
        library: &[LibraryModel],
    ) -> Result<(DownloadId, Option<u32>), DownloadError> {
        let key = key_of_variant(repo_id, variant);
        let other = library
            .iter()
            .find(|entry| entry.model.id != held.model.id && key_of_model(entry) == key);
        if let Some(other) = other {
            return Err(DownloadError::conflict(format!(
                "The files '{}' would be updated to are the ones of '{}' (ID {}), which is in the \
                 library too. Remove one of the two models.",
                held.model.name, other.model.name, other.model.id
            )));
        }

        let resolution = resolver.resolve_update(snapshot, variant, held).await?;
        let id = DownloadId::new(repo_id, Some(&resolution.label));
        let upgrade = Upgrade {
            model_id: held.model.id,
            beside: match held.own_folder() {
                Some(_) => None,
                None => Some(held.folder().path().to_path_buf()),
            },
        };
        let position = self.enqueue_group(&id, &resolution, Some(&upgrade)).await?;
        if let Some(position) = position {
            tracing::info!(
                id = %id,
                position,
                model_id = held.model.id,
                commit = %resolution.commit(),
                files = resolution.files.len(),
                "Update queued"
            );
            self.queue_notify.notify_one();
            self.publish().await;
        }
        Ok((id, position))
    }
}

/// The model in `library` that a download of `variant` of `repo_id` is of.
///
/// It is the one with the same key, or else the one model of the repository
/// whose first weights file is in that variant now
/// ([`RepoSnapshot::variant_of_weights`]), as when its file was split. A
/// model whose own files the repository has elsewhere, or not at all, is not
/// this one, whatever it is labelled, and neither is any where two could be:
/// the download then adds a model and deletes nothing.
pub(super) fn held_as<'a>(
    library: &'a [LibraryModel],
    repo_id: &str,
    snapshot: &RepoSnapshot,
    variant: &HfQuantInfo,
) -> Option<&'a LibraryModel> {
    let key = key_of_variant(repo_id, variant);
    if let Some(same) = library.iter().find(|entry| key_of_model(entry) == key) {
        return Some(same);
    }
    let is_of_it = |entry: &&LibraryModel| {
        entry.model.hf_repo_id.as_deref() == Some(repo_id)
            && entry
                .first_weights()
                .and_then(|weights| snapshot.variant_of_weights(weights))
                .is_some_and(|found| found.file_paths == variant.file_paths)
    };
    let mut found = library.iter().filter(is_of_it);
    match (found.next(), found.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

/// The key a model of `variant` of `repo_id` has in the library.
fn key_of_variant(repo_id: &str, variant: &HfQuantInfo) -> Option<String> {
    let first = variant.file_paths.first()?;
    Some(hub_model_key(repo_id, first))
}

/// The key `entry` has by its repository and its records; `None` for a model
/// that did not come from the Hub.
fn key_of_model(entry: &LibraryModel) -> Option<String> {
    let repo_id = entry.model.hf_repo_id.as_deref()?;
    Some(hub_model_key(repo_id, entry.first_weights()?))
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
