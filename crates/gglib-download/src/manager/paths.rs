//! Destination path planning for downloads.
//!
//! This module handles the planning and creation of download destinations:
//! the models directory a download goes under, and its model's folder there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};

use gglib_core::download::{DownloadError, DownloadId};
use gglib_core::paths::{repository_dir, resolve_models_dir};
use gglib_core::ports::ResolvedFile;

use super::DownloadManagerImpl;
use crate::queue::QueuedItem;

impl DownloadManagerImpl {
    /// The models directory of each download that has started. A std mutex:
    /// it is taken for a moment, with no other std mutex held, and never
    /// across an await.
    pub(super) fn directories(&self) -> MutexGuard<'_, HashMap<DownloadId, PathBuf>> {
        self.directories
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The models directory a download starting now goes under: the one the
    /// config names, or with none the one [`resolve_models_dir`] answers now.
    pub(super) fn current_models_directory(&self) -> Result<PathBuf, DownloadError> {
        if let Some(named) = &self.config.models_directory {
            return Ok(named.clone());
        }
        let resolved = resolve_models_dir(None).map_err(|e| {
            DownloadError::other(format!("Could not resolve the models directory: {e}"))
        })?;
        Ok(resolved.path)
    }

    /// Where `item`'s file goes: in the folder it was resolved to, where the
    /// model it updates has it, or else in the folder of the repository it is
    /// fetched from, under the models directory its download started with.
    /// That is a new model's folder, except for an image model's companion,
    /// which goes in its own repository's folder: one place for the file,
    /// whichever model's download fetches it, so the next finds it there.
    ///
    /// A download's first file takes the directory current as it starts,
    /// and the files after it take the same one, until the download ends
    /// and `end_download` drops it. So the next download, the same one
    /// queued again included, goes where the directory resolves then, and a
    /// download part fetched is not split across two.
    pub(super) fn destination(
        &self,
        item: &QueuedItem,
    ) -> Result<DownloadDestination, DownloadError> {
        let started_under = self.directories().get(&item.id).cloned();
        let models_directory = if let Some(kept) = started_under {
            kept
        } else {
            let current = self.current_models_directory()?;
            self.directories().insert(item.id.clone(), current.clone());
            current
        };
        Ok(DownloadDestination {
            model_dir: folder_of(&item.file, &models_directory),
            files: Self::extract_files(item),
        })
    }
}

/// The folder `file` goes in, its download under `models_directory`.
pub(super) fn folder_of(file: &ResolvedFile, models_directory: &Path) -> PathBuf {
    file.folder
        .clone()
        .unwrap_or_else(|| repository_dir(models_directory, &file.repo))
}

/// A planned download destination.
#[derive(Debug, Clone)]
pub(crate) struct DownloadDestination {
    /// The model directory where files will be stored.
    pub model_dir: PathBuf,
    /// The files to download (relative paths within the model dir).
    pub files: Vec<String>,
}

impl DownloadDestination {
    /// Ensure the model directory exists, creating it if necessary.
    pub(crate) fn ensure_dir(&self) -> Result<(), DownloadError> {
        if !self.model_dir.exists() {
            std::fs::create_dir_all(&self.model_dir)
                .map_err(|e| DownloadError::io("create_dir", e.to_string()))?;
        }
        Ok(())
    }

    /// Get the primary file path (first file in the list).
    pub(crate) fn primary_path(&self) -> Option<PathBuf> {
        self.files.first().map(|f| self.model_dir.join(f))
    }
}

#[cfg(test)]
#[path = "models_directory_tests.rs"]
mod models_directory_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A file goes in its repository's folder under the models directory,
    /// or in the folder it was resolved to.
    #[test]
    fn a_file_goes_in_its_repositorys_folder_or_the_models_own() {
        let file = ResolvedFile::stand_in("model.gguf", 1).in_repo("unsloth/Llama-3-GGUF");
        let models = Path::new("/models");
        assert_eq!(
            folder_of(&file, models),
            Path::new("/models/unsloth_Llama-3-GGUF")
        );

        let held = ResolvedFile {
            folder: Some(PathBuf::from("/elsewhere/mine")),
            ..file
        };
        assert_eq!(folder_of(&held, models), Path::new("/elsewhere/mine"));
    }

    #[test]
    fn the_primary_path_is_the_first_file() {
        let dest = DownloadDestination {
            model_dir: PathBuf::from("/models/test_model"),
            files: vec!["file1.gguf".to_string(), "file2.gguf".to_string()],
        };

        assert_eq!(
            dest.primary_path(),
            Some(PathBuf::from("/models/test_model/file1.gguf"))
        );
    }
}
