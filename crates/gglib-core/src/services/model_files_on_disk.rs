//! Which files on disk a model uses.
//!
//! A model uses its weights and their later shards, its projector, the
//! files its component links name, and every file its records name, read in
//! its folder ([`recorded_files`]). Whether two paths name one file is the
//! file system's to say, not their spelling's ([`same_file()`]).

use std::io;
use std::path::{Path, PathBuf};

use same_file::Handle;

use super::catalog::weights_paths;
use super::model_links::resolved_or_literal;
use crate::domain::{Model, ModelFile, recorded_files};

/// A file on disk a model uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileOnDisk {
    /// The file as the model names it: the path to open or delete.
    pub path: PathBuf,
    /// The file as it resolves on disk.
    pub resolved: PathBuf,
    /// The path the model's record of the file holds, when it has one.
    pub record: Option<String>,
}

/// Every file on disk `model`, whose records are `records`, uses, each
/// once: its weights and their later shards, its projector, its component
/// links, then each file a record names that is none of those.
///
/// Every path is resolved, which asks the file system: call it off the
/// async threads when that matters.
#[must_use]
pub fn files_on_disk(model: &Model, records: &[ModelFile]) -> Vec<FileOnDisk> {
    let named = weights_paths(&model.file_path)
        .into_iter()
        .chain(model.projector_path.clone())
        .chain(model.components.iter().map(|link| link.path.clone()))
        .map(|path| (path, None));
    let recorded = recorded_files(model, records)
        .into_iter()
        .zip(records.iter().map(|record| Some(record.file_path.clone())));
    let mut files: Vec<FileOnDisk> = Vec::new();
    for (path, record) in named.chain(recorded) {
        let resolved = resolved_or_literal(&path);
        match files.iter_mut().find(|file| file.resolved == resolved) {
            Some(file) => {
                if file.record.is_none() {
                    file.record = record;
                }
            }
            None => files.push(FileOnDisk {
                path,
                resolved,
                record,
            }),
        }
    }
    files
}

/// Whether `model`, whose records are `records`, uses the file at `path`
/// ([`files_on_disk`], [`same_file()`]).
#[must_use]
pub fn uses_file(model: &Model, records: &[ModelFile], path: &Path) -> bool {
    files_on_disk(model, records)
        .iter()
        .any(|file| same_file(path, &file.path) == Some(true))
}

/// Whether `one` and `other` name the same file on disk.
///
/// They do when they resolve to one path, and when the file system says the
/// two are one file: a disk that ignores case holds one file under every
/// spelling of its name, and resolving a path may keep the spelling asked
/// for. Two hard links are one file too.
///
/// A path with a file and one with none are two files. Two paths with none
/// are one when their names are, ASCII case ignored, which a disk may do
/// once there is a file. `None` when what is at either cannot be read.
#[must_use]
pub fn same_file(one: &Path, other: &Path) -> Option<bool> {
    let (one_at, other_at) = (place(one), place(other));
    if one_at == other_at {
        return Some(true);
    }
    match (opened(one), opened(other)) {
        (Ok(Some(one)), Ok(Some(other))) => Some(one == other),
        // A disk that ignores case would have opened both.
        (Ok(Some(_)), Ok(None)) | (Ok(None), Ok(Some(_))) => Some(false),
        (Ok(None), Ok(None)) => Some(
            one_at
                .as_os_str()
                .eq_ignore_ascii_case(other_at.as_os_str()),
        ),
        _ => None,
    }
}

/// The file at `path` held open, which is what it is told from others by;
/// `None` when there is none.
fn opened(path: &Path) -> io::Result<Option<Handle>> {
    match Handle::from_path(path) {
        Ok(file) => Ok(Some(file)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Where `path` is: as it resolves, or, with no file there, its name in its
/// folder as that resolves.
pub(super) fn place(path: &Path) -> PathBuf {
    let resolved = crate::paths::canonical(path).ok();
    let in_its_folder = || {
        let folder = crate::paths::canonical(path.parent()?).ok()?;
        Some(folder.join(path.file_name()?))
    };
    resolved
        .or_else(in_its_folder)
        .unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
#[path = "model_files_on_disk_tests.rs"]
mod tests;
