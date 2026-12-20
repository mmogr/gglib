//! The one answer to "is there an update for this model": its files'
//! records compared with what its repository holds now, and the line a
//! person reads.
//!
//! [`update_check`] is the comparison, made by each record's role: the
//! weights against the files of the variant the model is of
//! ([`RepoSnapshot::stored_variant`]), by path; the projector against the repository's file at its path; an image
//! model's components not at all, since each lives in a repository of its
//! own. A file is changed when its SHA-256 on the Hub is not the one
//! recorded, added when the variant holds it and no record does, and gone
//! when a record names it and the Hub does not hold it. The repository's
//! commit is not compared: a commit that touches none of the model's files
//! changes nothing.
//!
//! [`update_line`] is the one place the answer's words are written: `gglib
//! model check-updates` prints them, the route serves them on the answer,
//! and the state-words test records them in
//! `contracts/vocabulary/words.json`.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::domain::{ModelFile, ModelFileRole};
use crate::ports::RepositoryError;
use crate::ports::huggingface::{HfFileInfo, HfPortError, RepoSnapshot, no_sha256_refusal};

/// How one file of a model differs from what its repository holds now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum FileChangeKind {
    /// The Hub gives the file another SHA-256 than its record holds.
    Changed,
    /// The model's variant holds the file, and the model has no record of
    /// it.
    Added,
    /// The model has a record of the file, and the Hub does not hold it
    /// where the record says.
    Gone,
}

impl FileChangeKind {
    /// The word a person reads beside the file's path: its name on the
    /// wire.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::Added => "added",
            Self::Gone => "gone",
        }
    }
}

/// One file that differs, by its path in the repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub struct FileChange {
    /// The file's path in the repository.
    pub path: String,
    /// How it differs.
    pub change: FileChangeKind,
}

/// A model's update check: the files that differ from what its repository
/// holds now, and the line a person reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub struct UpdateCheck {
    /// The model checked.
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    pub model_id: i64,
    /// Whether no file's record differs from what the repository holds. The
    /// files on disk are not read here: an upgrade checks those too.
    pub up_to_date: bool,
    /// The files that differ: the changed ones, then the added, then the
    /// gone, each by path.
    pub changes: Vec<FileChange>,
    /// The check as a person reads it ([`update_line`]): `Up to date`, or
    /// `2 files changed, 1 added`.
    pub line: String,
}

/// Why a model's files could not be compared with its repository.
#[derive(Debug)]
pub enum UpdateCheckError {
    /// The model did not come from Hugging Face, or names no variant there:
    /// there is nothing to compare its files with.
    NotFromHub {
        /// The model's name.
        name: String,
    },
    /// The Hub's own answer: its rate limit, a repository it does not have,
    /// a variant it does not have ([`HfPortError::QuantizationNotFound`]), or
    /// a failure to answer.
    Hub(HfPortError),
    /// A file the comparison needs has no SHA-256 on Hugging Face
    /// ([`no_sha256_refusal`]'s sentence).
    NoSha256(String),
    /// The model or its records could not be read.
    Repository(RepositoryError),
}

impl fmt::Display for UpdateCheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFromHub { name } => write!(
                f,
                "'{name}' did not come from HuggingFace, so there is nothing to compare its \
                 files with"
            ),
            Self::Hub(HfPortError::QuantizationNotFound {
                model_id,
                quantization,
            }) => write!(
                f,
                "No variant of {model_id} is labelled '{quantization}' any more, so this \
                 model's files cannot be found there. The files on disk are as they were"
            ),
            Self::Hub(e) => write!(f, "Could not ask Hugging Face: {e}"),
            Self::NoSha256(said) => f.write_str(said),
            Self::Repository(e) => write!(f, "Could not read the model: {e}"),
        }
    }
}

impl std::error::Error for UpdateCheckError {}

/// The check as a person reads it, from how many files are changed, added
/// and gone.
///
/// `Up to date` when none is, else each count that is not zero in that
/// order, the first naming files: `1 file changed`, `2 files changed, 1
/// added, 1 gone`, `1 file added, 2 gone`.
#[must_use]
pub fn update_line(changed: usize, added: usize, gone: usize) -> String {
    let counts = [(changed, "changed"), (added, "added"), (gone, "gone")];
    let mut parts = counts.iter().filter(|(count, _)| *count > 0);
    let Some((first, word)) = parts.next() else {
        return "Up to date".to_owned();
    };
    let files = if *first == 1 { "file" } else { "files" };
    std::iter::once(format!("{first} {files} {word}"))
        .chain(parts.map(|(count, word)| format!("{count} {word}")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The SHA-256 the Hub gives `file`, or the refusal when it gives none.
fn listed_sha256<'a>(file: &'a HfFileInfo, repo: &str) -> Result<&'a str, UpdateCheckError> {
    file.sha256
        .as_deref()
        .ok_or_else(|| UpdateCheckError::NoSha256(no_sha256_refusal(&file.path, repo)))
}

/// Model `model_id`'s update check: its `records` compared with `snapshot`,
/// its repository now, at the variant the model is of. `label` is the
/// model's stored label.
///
/// A model with no records reads every file of its variant as added.
///
/// # Errors
///
/// - [`UpdateCheckError::Hub`] with [`HfPortError::QuantizationNotFound`]
///   when no variant of the repository is the model's
///   ([`RepoSnapshot::stored_variant`])
/// - [`UpdateCheckError::NoSha256`] when a file of the variant, or the
///   projector a record names, has no SHA-256 on the Hub
pub fn update_check(
    model_id: i64,
    records: &[ModelFile],
    snapshot: &RepoSnapshot,
    label: &str,
) -> Result<UpdateCheck, UpdateCheckError> {
    let repo = snapshot.model_id();
    let weights: Vec<&ModelFile> = records
        .iter()
        .filter(|record| record.role == ModelFileRole::Weights)
        .collect();
    let first = weights.first().map(|record| record.file_path.as_str());
    let variant = snapshot
        .stored_variant(first, label)
        .map_err(UpdateCheckError::Hub)?;
    let variant = snapshot.files_of(&variant);

    let mut changes = Vec::new();
    for file in &variant {
        let listed = listed_sha256(file, repo)?;
        match weights.iter().find(|record| record.file_path == file.path) {
            Some(record) if record.sha256 != listed => {
                changes.push((FileChangeKind::Changed, file.path.clone()));
            }
            Some(_) => {}
            None => changes.push((FileChangeKind::Added, file.path.clone())),
        }
    }
    for record in &weights {
        if !variant.iter().any(|file| file.path == record.file_path) {
            changes.push((FileChangeKind::Gone, record.file_path.clone()));
        }
    }
    for record in records
        .iter()
        .filter(|record| record.role == ModelFileRole::Projector)
    {
        match snapshot.file(&record.file_path) {
            Some(file) if listed_sha256(file, repo)? != record.sha256 => {
                changes.push((FileChangeKind::Changed, record.file_path.clone()));
            }
            Some(_) => {}
            None => changes.push((FileChangeKind::Gone, record.file_path.clone())),
        }
    }
    changes.sort();

    let count = |kind| changes.iter().filter(|(k, _)| *k == kind).count();
    let line = update_line(
        count(FileChangeKind::Changed),
        count(FileChangeKind::Added),
        count(FileChangeKind::Gone),
    );
    Ok(UpdateCheck {
        model_id,
        up_to_date: changes.is_empty(),
        changes: changes
            .into_iter()
            .map(|(change, path)| FileChange { path, change })
            .collect(),
        line,
    })
}

#[cfg(test)]
#[path = "model_update_check_tests.rs"]
mod tests;
