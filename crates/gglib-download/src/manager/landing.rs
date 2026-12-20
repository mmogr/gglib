//! What becomes of a download once every file of it is verified.
//!
//! The files are put in place and the model is registered, both or neither
//! (`swap.rs`), and then an update deletes what it left behind, by the rule
//! of [`gglib_core::services::left_behind`] and
//! [`gglib_core::services::InUse`].

use std::path::{Path, PathBuf};

use gglib_core::domain::LibraryModel;
use gglib_core::download::{DownloadError, DownloadOutcome, DownloadPhase};
use gglib_core::events::AppEvent;
use gglib_core::ports::{CompletedDownload, RegisteredDownload};
use gglib_core::services::{InUse, delete_file, left_behind, remove_empty_folders, same_file};

use super::ending::Ending;
use super::group_completion::{self, UpdateCounts};
use super::paths::folder_of;
use super::shard_group_tracker::GroupComplete;
use super::swap::{LandedFile, Swap};
use super::{DownloadManagerImpl, on_blocking_thread, worker};
use crate::executor::Landed;
use crate::queue::QueuedItem;

/// The files an update leaves behind, as they were before it.
#[derive(Debug, Default)]
struct Leaving {
    /// Every file the model's old records name that the new files are not.
    files: Vec<PathBuf>,
    /// Those of them no other model uses, and that are none of the new files
    /// on disk: what is about to be deleted.
    going: Vec<PathBuf>,
    /// The model's file, when its owner pointed the model there and no new
    /// file is that one.
    elsewhere: Option<PathBuf>,
}

impl DownloadManagerImpl {
    /// Put a download's verified files in place and register its model: both
    /// or neither.
    ///
    /// This is the single point of model registration, called only when
    /// every file of a group is verified (or for single-file downloads).
    /// Nothing is replaced or deleted while a model being served uses it, and
    /// when a file cannot be put in place or the model cannot be registered,
    /// every old file is put back. Answers how the download ended.
    ///
    /// An update is registered in its model's row, and then deletes the files
    /// it left behind that no model uses.
    pub(super) async fn register_completed_model(
        &self,
        item: &QueuedItem,
        complete: GroupComplete,
    ) -> Ending {
        self.land(item, complete).await.unwrap_or_else(|error| {
            tracing::warn!(id = %item.id, %error, "The download was not registered");
            DownloadOutcome::Failed { error }.into()
        })
    }

    async fn land(&self, item: &QueuedItem, complete: GroupComplete) -> Result<Ending, String> {
        let files = complete.files.clone();
        let staged = |file: &&LandedFile| matches!(file.landed, Landed::Staged(_));
        let fetched = files.iter().filter(staged).count();
        let matched = files.len() - fetched;
        let completed = complete.into_completed_download();

        let said = |error: DownloadError| error.to_string();
        let new = completed.all_paths.clone();
        let leaving = self.leaving(item, new.clone()).await.map_err(said)?;
        self.refuse_if_served(&files, &leaving.going)
            .await
            .map_err(said)?;
        let swap = on_blocking_thread(move || Swap::put_in_place(&files))
            .await
            .unwrap_or_else(|| Err(DownloadError::other("The files could not be put in place")))
            .map_err(said)?;
        if let Some(meter) = self.meters().get_mut(&item.id) {
            meter.all_in_place();
        }
        self.set_phase(&item.id, DownloadPhase::Registering).await;

        let into = item.upgrade.as_ref().map(|upgrade| upgrade.model_id);
        let registered = match self.model_registrar.register_model(&completed, into).await {
            Ok(registered) => registered,
            Err(error) => {
                let left = on_blocking_thread(move || swap.roll_back()).await;
                let left = left.unwrap_or_default();
                return Err(format!("Registration failed: {error}{left}"));
            }
        };
        on_blocking_thread(move || swap.commit()).await;
        log_registered(&completed, &registered);

        if into.is_none() {
            return Ok(group_completion::added(&completed, &registered).into());
        }
        let model = (&registered.model).into();
        self.event_emitter.emit(AppEvent::model_updated(model));
        let (removed, not_removed) = self.delete_left_behind(leaving.files, new).await;
        let counts = UpdateCounts {
            fetched,
            matched,
            removed,
            not_removed,
            left_at: leaving.elsewhere,
        };
        Ok(group_completion::updated(&completed, &registered, &counts))
    }

    /// Refuse an update that would delete a file a model being served uses,
    /// before its first file is fetched: `item` is the file about to be, and
    /// its download goes under `models_directory`.
    pub(super) async fn refuse_to_leave_served(
        &self,
        item: &QueuedItem,
        models_directory: &Path,
    ) -> Result<(), DownloadError> {
        let first = item
            .shard_info
            .as_ref()
            .is_none_or(|it| it.shard_index == 0);
        if item.upgrade.is_none() || !first {
            return Ok(());
        }
        let place = |file| folder_of(file, models_directory).join(&file.path);
        let new = item.download.files.iter().map(place).collect();
        let leaving = self.leaving(item, new).await?;
        self.refuse_if_served(&[], &leaving.going).await
    }

    /// What the download of `item`, whose files are `new`, leaves behind
    /// when it is an update: nothing for a download that adds a model.
    ///
    /// The model is read as it is before anything is replaced, its records
    /// with it. One that is gone by now fails the download there.
    async fn leaving(
        &self,
        item: &QueuedItem,
        new: Vec<PathBuf>,
    ) -> Result<Leaving, DownloadError> {
        let Some(upgrade) = &item.upgrade else {
            return Ok(Leaving::default());
        };
        let model_id = upgrade.model_id;
        let (held, others): (Vec<LibraryModel>, Vec<LibraryModel>) = self
            .library()
            .await?
            .into_iter()
            .partition(|entry| entry.model.id == model_id);
        let Some(old) = held.into_iter().next() else {
            return Err(DownloadError::not_found(
                "The model was removed while its files were downloaded",
            ));
        };
        on_blocking_thread(move || {
            let files = left_behind(&old, &new);
            let in_use = InUse::of(&new, &others);
            let mut going = files.clone();
            going.retain(|file| !in_use.has(file));
            let its_file = old.model.file_path.clone();
            let is_left = |new: &PathBuf| same_file(&its_file, new) == Some(false);
            let is_elsewhere = old.own_folder().is_none() && its_file.is_file();
            let elsewhere = (is_elsewhere && new.iter().all(is_left)).then_some(its_file);
            Leaving {
                files,
                going,
                elsewhere,
            }
        })
        .await
        .ok_or_else(|| DownloadError::other("The model's old files could not be read"))
    }

    /// Refuse to go on while a model being served uses a file of `files` that
    /// would be replaced, or one of `going`, which would be deleted.
    async fn refuse_if_served(
        &self,
        files: &[LandedFile],
        going: &[PathBuf],
    ) -> Result<(), DownloadError> {
        let Some(served) = self.served.get() else {
            return Ok(());
        };
        let replaced = files
            .iter()
            .filter(|file| matches!(file.landed, Landed::Staged(_)) && file.path.exists())
            .map(|file| &file.path);
        for path in replaced.chain(going) {
            worker::may_be_replaced(served.as_ref(), path)
                .await
                .map_err(DownloadError::conflict)?;
        }
        Ok(())
    }

    /// Delete those of `files`, what an update that brought `new` left
    /// behind, that no model in the library as it is now uses, and the
    /// folders that empties.
    ///
    /// Each is compared on disk just before it is deleted: now that the new
    /// files are in place, an old path may be one of them by another
    /// spelling. Answers how many are gone, and a sentence for each that could not be
    /// deleted. Nothing is deleted when the library cannot be read.
    async fn delete_left_behind(
        &self,
        files: Vec<PathBuf>,
        new: Vec<PathBuf>,
    ) -> (usize, Vec<String>) {
        if files.is_empty() {
            return (0, Vec::new());
        }
        let library = match self.library().await {
            Ok(library) => library,
            Err(error) => {
                tracing::warn!(%error, "An update's old files were left on disk");
                return (0, vec![format!("Its old files were not deleted: {error}")]);
            }
        };
        let models_directory = self.current_models_directory().ok();
        on_blocking_thread(move || {
            let in_use = InUse::of(&new, &library);
            let mut removed = 0;
            let mut not_removed = Vec::new();
            for file in files {
                if in_use.has(&file) {
                    continue;
                }
                match delete_file(&file) {
                    Ok(was_there) => removed += usize::from(was_there),
                    Err(error) => {
                        tracing::warn!(path = %file.display(), %error, "An old file was not deleted");
                        not_removed
                            .push(format!("{} could not be deleted: {error}", file.display()));
                        continue;
                    }
                }
                if let Some(models_directory) = &models_directory {
                    remove_empty_folders(&file, models_directory);
                }
            }
            (removed, not_removed)
        })
        .await
        .unwrap_or_default()
    }
}

/// Log how `completed` was registered, and what of it was not linked.
fn log_registered(completed: &CompletedDownload, registered: &RegisteredDownload) {
    let model_id = registered.model.id;
    tracing::info!(
        model_id,
        model_name = %registered.model.name,
        shard_count = group_completion::shard_count(completed),
        "Model registered successfully"
    );
    if let Some(reason) = &registered.projector_refusal {
        tracing::warn!(model_id, reason, "Projector not linked");
    }
    for reason in &registered.component_refusals {
        tracing::warn!(model_id, reason, "Component not linked");
    }
}
