//! Which files on disk a model uses.
//!
//! A model uses its weights and their later shards, its projector, the
//! files its component links name, and every file its records name, read in
//! its folder ([`ModelFolder`]). Two models use the same file when the two
//! paths resolve to one ([`resolved_or_literal`]): a file reached through a
//! link, or named in two spellings, is one file.

use std::path::PathBuf;

use super::catalog::weights_paths;
use super::model_links::resolved_or_literal;
use crate::domain::{Model, ModelFile, ModelFolder};

/// A file on disk a model uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileOnDisk {
    /// The file as the model names it: the path to open or delete.
    pub path: PathBuf,
    /// The file as it resolves on disk: two models use the same file
    /// exactly when these are equal.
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
    let folder = ModelFolder::of(&model.file_path, records);
    let named = weights_paths(&model.file_path)
        .into_iter()
        .chain(model.projector_path.clone())
        .chain(model.components.iter().map(|link| link.path.clone()))
        .map(|path| (path, None));
    let recorded = records.iter().map(|record| {
        (
            folder.file(&record.file_path),
            Some(record.file_path.clone()),
        )
    });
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
/// ([`files_on_disk`]), the two compared as they resolve.
#[must_use]
pub fn uses_file(model: &Model, records: &[ModelFile], path: &std::path::Path) -> bool {
    let wanted = resolved_or_literal(path);
    files_on_disk(model, records)
        .iter()
        .any(|file| file.resolved == wanted)
}

#[cfg(test)]
#[path = "model_files_on_disk_tests.rs"]
mod tests;
