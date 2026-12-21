//! Whether the disk has room for what an update is still to fetch.
//!
//! An update's files are staged beside the ones they replace, so a disk that
//! held the model may not hold both. What is asked before each fetch counts
//! only what is certain: the file about to be fetched, and each later one
//! whose destination holds nothing, or a file of another size. A later file
//! of the right size may turn out to match, and is counted when its turn
//! comes. What a part already holds is taken off.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gglib_core::download::DownloadError;
use gglib_core::ports::{FreeBytes, ResolvedFile};

use super::{DownloadManagerImpl, on_blocking_thread, paths::folder_of};
use crate::executor::{RoomCheck, left_to_fetch};
use crate::queue::QueuedItem;

impl DownloadManagerImpl {
    /// The check `item`'s fetch asks first: there is one for a file of an
    /// update, where something says how much room a disk has.
    pub(super) fn room_for(&self, item: &QueuedItem, models_directory: &Path) -> Option<RoomCheck> {
        let free = self.config.free_bytes.clone()?;
        item.upgrade.as_ref()?;
        let at = item.shard_info.as_ref()?.shard_index as usize;
        let coming: Arc<[(PathBuf, ResolvedFile)]> = item
            .download
            .files
            .iter()
            .skip(at)
            .map(|file| {
                let dest = folder_of(file, models_directory).join(&file.path);
                (dest, file.clone())
            })
            .collect();
        Some(Arc::new(move || {
            let (free, coming) = (free.clone(), Arc::clone(&coming));
            Box::pin(async move {
                on_blocking_thread(move || enough(&free, &coming))
                    .await
                    .unwrap_or(Ok(()))
            })
        }))
    }
}

/// Whether the disk the first of `coming` goes to has room for it and for
/// the later ones that are certain to be fetched. One whose room cannot be
/// read has enough.
fn enough(free: &FreeBytes, coming: &[(PathBuf, ResolvedFile)]) -> Result<(), DownloadError> {
    let Some((first, later)) = coming.split_first() else {
        return Ok(());
    };
    let left =
        |(dest, file): &(PathBuf, ResolvedFile)| left_to_fetch(dest, file.size, &file.sha256);
    let needed = left(first)
        + later
            .iter()
            .filter(|file| !may_match(file))
            .map(left)
            .sum::<u64>();
    match free.on_disk_of(&nearest(&first.0)) {
        Some(free) if free < needed => Err(DownloadError::no_space(needed, free)),
        _ => Ok(()),
    }
}

/// Whether the file at its destination is as long as the Hub lists it, or as
/// its record has it, and so may be kept.
fn may_match((dest, file): &(PathBuf, ResolvedFile)) -> bool {
    std::fs::metadata(dest).is_ok_and(|there| {
        there.len() == file.size
            || file
                .recorded
                .as_ref()
                .is_some_and(|recorded| recorded.size == there.len())
    })
}

/// The nearest folder above `path` that is there, as it resolves: which disk
/// a path is on is read from its mount point, and a link may lead to another.
fn nearest(path: &Path) -> PathBuf {
    path.ancestors()
        .skip(1)
        .find_map(|folder| gglib_core::paths::canonical(folder).ok())
        .unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
#[path = "room_tests.rs"]
mod tests;
