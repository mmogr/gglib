//! Keeping the files of a model whose file its owner pointed elsewhere, when
//! they are what its repository holds.
//!
//! Such a model's folder is not one a download made, so nothing in it is
//! replaced or deleted, and an update goes to the models directory. But when
//! every weights file the update brings is beside the model's file already,
//! the model is as it should be, and stays where it is.

use std::path::Path;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use gglib_core::download::DownloadError;
use gglib_core::ports::ResolvedFile;

use super::swap::LandedFile;
use super::worker::callbacks;
use super::{DownloadManagerImpl, ProgressUpdate};
use crate::executor::{FileCounter, Landed, NoticeCallback, read_as};
use crate::queue::QueuedItem;

impl DownloadManagerImpl {
    /// `item`'s file, when it is kept beside the model's own.
    ///
    /// Which of the download's files are is settled once, before the first
    /// is fetched ([`found_beside`]), and the rest of the download goes by
    /// that.
    pub(super) async fn kept_beside(
        &self,
        item: &QueuedItem,
        cancel: &CancellationToken,
        progress_tx: &watch::Sender<ProgressUpdate>,
    ) -> Result<Option<LandedFile>, DownloadError> {
        let upgrade = item.upgrade.as_ref();
        let Some(folder) = upgrade.and_then(|upgrade| upgrade.beside.as_deref()) else {
            return Ok(None);
        };
        if item.file.component.is_some() {
            return Ok(None);
        }
        let (progress, notice) = callbacks(progress_tx);
        let settled = self
            .places()
            .get(&item.id)
            .and_then(|places| places.beside.clone());
        let found = if let Some(settled) = settled {
            settled
        } else {
            let found = found_beside(folder, &item.download.files, &notice, cancel).await?;
            if let Some(places) = self.places().get_mut(&item.id) {
                places.beside = Some(found.clone());
            }
            found
        };
        let path = folder.join(&item.file.path);
        let kept = found.into_iter().find(|file| file.path == path);
        if kept.is_some() {
            let size = item.file.size;
            FileCounter::new(Some(size), Some(progress)).finish(size);
        }
        Ok(kept)
    }
}

/// Those of `files`, a download's, that are in `folder` already: every
/// weights file, and the projector when it is there too. None at all unless
/// every weights file is, as a model's weights are in one folder.
///
/// A file is there when it hashes to what the Hub lists. None is read while
/// a weights file is missing or of another size.
async fn found_beside(
    folder: &Path,
    files: &[ResolvedFile],
    notice: &NoticeCallback,
    cancel: &CancellationToken,
) -> Result<Vec<LandedFile>, DownloadError> {
    let of_its_size = |file: &ResolvedFile| {
        std::fs::metadata(folder.join(&file.path)).is_ok_and(|there| there.len() == file.size)
    };
    if !files.iter().filter(|f| f.is_weights()).all(of_its_size) {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for file in files.iter().filter(|file| file.component.is_none()) {
        let path = folder.join(&file.path);
        match read_as(&path, file.size, &file.sha256, notice, cancel).await? {
            Some(seen) => found.push(LandedFile {
                path,
                landed: Landed::Beside(seen),
            }),
            None if file.is_weights() => return Ok(Vec::new()),
            None => {}
        }
    }
    Ok(found)
}
