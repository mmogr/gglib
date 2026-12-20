//! Which of a model's files may be deleted, and the folders that leaves
//! empty.
//!
//! The rule is closed. [`left_behind`] names the files an update leaves: only
//! those the model's old records name as its weights or its projector, in
//! its own folder, and that the new files are not. [`used_by_none`] takes
//! out every file a model in the library uses. Nothing else is ever deleted:
//! not a file no record names, not a component, not a projector linked by
//! hand.
//!
//! Everything here asks the file system: call it off the async threads.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use super::model_files_on_disk::files_on_disk;
use super::model_links::resolved_or_literal;
use crate::domain::{LibraryModel, ModelFileRole};

/// The files on disk that `old`, a model as it was before an update, is
/// recorded to have as its weights or its projector in its own folder, and
/// that are none of `new`, the files the update brought.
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
    let new: HashSet<PathBuf> = new.iter().map(|path| resolved_or_literal(path)).collect();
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
        .filter(|path| path.is_file())
        .filter(in_the_folder)
        .filter(|path| !new.contains(&resolved_or_literal(path)))
        .collect()
}

/// Those of `files` that no model in `library` uses
/// ([`files_on_disk`]), compared as they resolve on disk.
#[must_use]
pub fn used_by_none(files: Vec<PathBuf>, library: &[LibraryModel]) -> Vec<PathBuf> {
    let used: HashSet<PathBuf> = library
        .iter()
        .flat_map(|entry| files_on_disk(&entry.model, &entry.records))
        .map(|file| file.resolved)
        .collect();
    files
        .into_iter()
        .filter(|file| !used.contains(&resolved_or_literal(file)))
        .collect()
}

/// Remove each folder `file` was in that is now empty, from its own up to,
/// and not including, `models_dir`.
///
/// A folder outside `models_dir` is left alone. Both are compared as the file system resolves them, since the
/// library may record a path through a link (`/var` on macOS is one).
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
