//! Which of a model's files may be deleted, deleting one, and the folders
//! that leaves empty.
//!
//! The rule is closed. [`left_behind`] names the files an update leaves: only
//! those the model's old records name as its weights or its projector, in
//! its own folder, and that the new files are not. [`InUse`] says of each,
//! asked just before it is deleted, whether a model in the library uses it.
//! Nothing else is ever deleted, but for the copy a swap set aside beside
//! such a file ([`set_aside_copy`]): not a file no record names, not a
//! component, not a projector linked by hand.
//!
//! Everything here asks the file system: call it off the async threads.

use std::collections::HashSet;
use std::io;
use std::path::{Component, Path, PathBuf};

use super::model_files_on_disk::{files_on_disk, place, same_file};
use crate::domain::{LibraryModel, ModelFileRole};

/// Where the old copy of `file` is while a new one takes its place:
/// `<file>.replaced`, beside it.
#[must_use]
pub fn set_aside_copy(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".replaced");
    name.into()
}

/// The files that `old`, a model as it was before an update, is recorded to
/// have as its weights or its projector in its own folder, and that are none
/// of `new`, the files the update brings.
///
/// Each is on disk, or the copy a swap set aside of it is
/// ([`set_aside_copy`]), as after a process was killed between the two
/// renames. By name alone: whether a file here is one of the new ones under
/// another spelling is [`InUse`]'s to say, once those are in place.
///
/// A record that leads out of the folder, by a full path, by `..` or through
/// a link to a folder elsewhere, names no file here, and neither does any
/// record of a model whose file was pointed elsewhere
/// ([`LibraryModel::own_folder`]).
#[must_use]
pub fn left_behind(old: &LibraryModel, new: &[PathBuf]) -> Vec<PathBuf> {
    let Some(folder) = old.own_folder() else {
        return Vec::new();
    };
    let Ok(root) = crate::paths::canonical(folder.path()) else {
        return Vec::new();
    };
    let new: HashSet<PathBuf> = new.iter().map(|path| place(path)).collect();
    let in_the_folder = |path: &PathBuf| {
        path.parent()
            .and_then(|parent| crate::paths::canonical(parent).ok())
            .is_some_and(|parent| parent.starts_with(&root))
    };
    old.records
        .iter()
        .filter(|record| {
            matches!(
                record.role,
                ModelFileRole::Weights | ModelFileRole::Projector
            )
        })
        .filter(|record| {
            let mut parts = Path::new(&record.file_path).components();
            parts.all(|part| matches!(part, Component::Normal(_)))
        })
        .map(|record| folder.file(&record.file_path))
        .filter(|path| path.is_file() || (!path.exists() && set_aside_copy(path).is_file()))
        .filter(in_the_folder)
        .filter(|path| !new.contains(&place(path)))
        .collect()
}

/// The files that are not to be deleted: those an update brought, and every
/// file a model in the library uses.
#[derive(Debug)]
pub struct InUse(Vec<PathBuf>);

impl InUse {
    /// `new`, and each file of each model in `library` ([`files_on_disk`]).
    #[must_use]
    pub fn of(new: &[PathBuf], library: &[LibraryModel]) -> Self {
        let used = library
            .iter()
            .flat_map(|entry| files_on_disk(&entry.model, &entry.records))
            .map(|file| file.path);
        Self(new.iter().cloned().chain(used).collect())
    }

    /// Whether the file at `file` is one of them, compared as they are on
    /// disk now ([`same_file()`]). One that cannot be told from any of them is.
    ///
    /// The answer is of this moment: a file put in place since may be this
    /// one under another spelling. Ask just before the file is deleted.
    #[must_use]
    pub fn has(&self, file: &Path) -> bool {
        self.0
            .iter()
            .any(|used| same_file(file, used) != Some(false))
    }
}

/// Delete `file` and the copy a swap set aside of it. Answers whether `file`
/// was there. A copy that cannot be deleted is logged.
///
/// # Errors
///
/// When `file` is there and cannot be deleted; its copy is then left too.
pub fn delete_file(file: &Path) -> io::Result<bool> {
    let was_there = remove_if_there(file)?;
    let copy = set_aside_copy(file);
    if let Err(error) = remove_if_there(&copy) {
        tracing::warn!(path = %copy.display(), %error, "An old copy could not be deleted");
    }
    Ok(was_there)
}

/// Delete the file at `path`, and answer whether there was one.
///
/// # Errors
///
/// When it is there and cannot be deleted.
pub fn remove_if_there(path: &Path) -> io::Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Remove each folder `file` was in that is now empty, from its own up to,
/// and not including, `models_dir`.
///
/// A folder outside `models_dir` is left alone. Both are compared as the
/// file system resolves them, since the library may record a path through a
/// link (`/var` on macOS is one).
pub fn remove_empty_folders(file: &Path, models_dir: &Path) {
    let (Ok(models_dir), Some(Ok(folder))) = (
        crate::paths::canonical(models_dir),
        file.parent().map(crate::paths::canonical),
    ) else {
        return;
    };
    for folder in folder.ancestors() {
        if folder == models_dir || !folder.starts_with(&models_dir) {
            return;
        }
        // `remove_dir` refuses a folder with anything in it, which is the
        // only test of emptiness that cannot race a file being written.
        if std::fs::remove_dir(folder).is_err() {
            return;
        }
    }
}

#[cfg(test)]
#[path = "model_files_removal_tests.rs"]
mod tests;
