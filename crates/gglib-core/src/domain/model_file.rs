//! The files a model is made of, as the library records them.
//!
//! One record per file a download brought: a single-file model has one, a
//! sharded model one per shard, and a model fetched with a projector or an
//! image model's companions one for each of them too. Each holds the role
//! the file plays, and the size and SHA-256 the Hub listed for it, which
//! verification and the update check compare against.
//!
//! A record names a model's own file by its path in the repository, and
//! [`ModelFolder`] says where that file is on disk; it names an image
//! model's companion by its full path.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::{ComponentRole, Model};
use crate::paths::repository_dir;

/// What a file is to the model it is recorded for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum ModelFileRole {
    /// The model's weights, or one shard of them.
    Weights,
    /// The projector downloaded with the weights.
    Projector,
    /// An image model's companion, in the role it plays.
    Component(ComponentRole),
}

impl ModelFileRole {
    /// The role as a record stores it: `weights`, `projector`, or the
    /// component's role as a component link stores it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Weights => "weights",
            Self::Projector => "projector",
            Self::Component(role) => role.as_str(),
        }
    }
}

impl FromStr for ModelFileRole {
    type Err = String;

    /// The role a record stores, read back.
    fn from_str(stored: &str) -> Result<Self, Self::Err> {
        match stored {
            "weights" => Ok(Self::Weights),
            "projector" => Ok(Self::Projector),
            other => other
                .parse()
                .map(Self::Component)
                .map_err(|_| format!("no file role is stored as '{other}'")),
        }
    }
}

impl From<ModelFileRole> for String {
    fn from(role: ModelFileRole) -> Self {
        role.as_str().to_owned()
    }
}

impl TryFrom<String> for ModelFileRole {
    type Error = String;

    fn try_from(stored: String) -> Result<Self, Self::Error> {
        stored.parse()
    }
}

/// The record of one file of a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFile {
    /// The model it is a file of.
    pub model_id: i64,
    /// Its place among the model's files: the weights first, in shard order,
    /// then the projector, then an image model's companions.
    pub file_index: i32,
    /// Its path in the repository for a model's own file, its full path for
    /// an image model's companion.
    pub file_path: String,
    /// What it is to the model.
    pub role: ModelFileRole,
    /// Its size in bytes, as the Hub listed it.
    pub size: u64,
    /// Its SHA-256, as the Hub listed it: 64 lowercase hex characters.
    pub sha256: String,
}

/// A record to be written with its model's row, which gives it the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewModelFile {
    /// Its place among the model's files, as [`ModelFile::file_index`].
    pub file_index: i32,
    /// Its path, as [`ModelFile::file_path`].
    pub file_path: String,
    /// What it is to the model.
    pub role: ModelFileRole,
    /// Its size in bytes, as the Hub listed it.
    pub size: u64,
    /// Its SHA-256, as the Hub listed it: 64 lowercase hex characters.
    pub sha256: String,
}

impl NewModelFile {
    /// This record as it reads back once it is model `model_id`'s.
    #[must_use]
    pub fn of_model(self, model_id: i64) -> ModelFile {
        ModelFile {
            model_id,
            file_index: self.file_index,
            file_path: self.file_path,
            role: self.role,
            size: self.size,
            sha256: self.sha256,
        }
    }
}

/// The records written together with a model's row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelRecords {
    /// The model's own files, in place of the records it had. A component's
    /// is written only when the model links that very file in its role.
    pub files: Vec<NewModelFile>,
    /// Other models' records of files among them.
    pub same_file_elsewhere: Vec<SameFile>,
}

impl ModelRecords {
    /// The path of the first weights file in its repository: what a Hub
    /// model's key is made of.
    #[must_use]
    pub fn first_weights(&self) -> Option<&str> {
        self.files
            .iter()
            .find(|file| file.role == ModelFileRole::Weights)
            .map(|file| file.file_path.as_str())
    }
}

/// Another model's record of a file just recorded for a model, the same
/// file on disk: it takes the size and SHA-256 the file was just verified
/// at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SameFile {
    /// The other model.
    pub model_id: i64,
    /// Its record's path, as the record holds it.
    pub file_path: String,
    /// The size the file was just verified at.
    pub size: u64,
    /// The SHA-256 the file was just verified at.
    pub sha256: String,
}

/// A model in the library with the records of its files.
#[derive(Debug, Clone)]
pub struct LibraryModel {
    /// The model's row and its links.
    pub model: Model,
    /// Its records, in file order.
    pub records: Vec<ModelFile>,
}

impl LibraryModel {
    /// The path of its first weights file in its repository, as its record
    /// has it: what finds its variant there again.
    #[must_use]
    pub fn first_weights(&self) -> Option<&str> {
        self.records
            .iter()
            .find(|record| record.role == ModelFileRole::Weights)
            .map(|record| record.file_path.as_str())
    }

    /// The folder its files are in.
    #[must_use]
    pub fn folder(&self) -> ModelFolder {
        ModelFolder::of(&self.model.file_path, &self.records)
    }

    /// The folder a download made for its files, when the model's file is
    /// still there: named for its repository, as every download names one
    /// ([`repository_dir`]), with the file where its first record says.
    ///
    /// `None` for a model whose file was pointed elsewhere. A file there that
    /// has a record's name, `mmproj-F16.gguf` say, may be another model's, so
    /// nothing in that folder is the model's to replace or delete.
    #[must_use]
    pub fn own_folder(&self) -> Option<ModelFolder> {
        own_folder(&self.model, &self.records)
    }
}

/// [`LibraryModel::own_folder`] of `model`, whose records are `records`.
fn own_folder(model: &Model, records: &[ModelFile]) -> Option<ModelFolder> {
    let first = records
        .iter()
        .find(|record| record.role == ModelFileRole::Weights)?;
    is_where_a_download_wrote(model, &model.file_path, &first.file_path)
        .then(|| ModelFolder::of(&model.file_path, records))
}

/// Whether `file` is where a download of `model` writes the file `row`
/// records: at that path in a folder named for the model's repository
/// ([`repository_dir`]), ASCII case ignored.
fn is_where_a_download_wrote(model: &Model, file: &Path, row: &str) -> bool {
    let row = Path::new(row);
    let Some(repo) = model.hf_repo_id.as_deref() else {
        return false;
    };
    let made = repository_dir(Path::new(""), repo);
    row.is_relative()
        && ends_with(file, row)
        && file
            .ancestors()
            .nth(row.components().count())
            .and_then(Path::file_name)
            .is_some_and(|name| name.eq_ignore_ascii_case(made.as_os_str()))
}

/// Where on disk the file of each of `records`, the records of `model`, is,
/// in their order: in the model's folder ([`ModelFolder`]).
///
/// The projector of a model whose file was pointed elsewhere is where the
/// model's link has it, when that is where a download wrote it: the link did
/// not move with the weights, and a file of that name beside them may be
/// another model's. A link to a file of that name in any other folder was
/// made by hand, and is not the recorded file.
#[must_use]
pub fn recorded_files(model: &Model, records: &[ModelFile]) -> Vec<PathBuf> {
    let folder = ModelFolder::of(&model.file_path, records);
    let linked = match own_folder(model, records) {
        Some(_) => None,
        None => model.projector_path.as_deref(),
    };
    records
        .iter()
        .map(|record| match linked {
            Some(link)
                if record.role == ModelFileRole::Projector
                    && is_where_a_download_wrote(model, link, &record.file_path) =>
            {
                link.to_path_buf()
            }
            _ => folder.file(&record.file_path),
        })
        .collect()
}

/// Whether `path` ends with the names of `tail`, ASCII case ignored.
///
/// A repository that renames a folder or a file by case alone is written
/// over the old name on a disk that ignores case, and the disk may keep the
/// old spelling: the model's path then has that one, and its record the new.
fn ends_with(path: &Path, tail: &Path) -> bool {
    let mut names = path.components().rev();
    tail.components().rev().all(|name| {
        names
            .next()
            .is_some_and(|there| there.as_os_str().eq_ignore_ascii_case(name.as_os_str()))
    })
}

/// The folder a model's download wrote its files in, which every one of its
/// rows is read in.
///
/// A download writes each file at its path in the repository under one
/// folder, and the model's file is its first weights file, the first row. So
/// the folder is that file with the first row's path taken off its end:
/// `…/owner_repo` for `…/owner_repo/BF16/X-00001-of-00002.gguf` and the row
/// `BF16/X-00001-of-00002.gguf`, where a projector at the repository's root
/// is. ASCII case is ignored, as a disk may. A file that does not end with
/// that row, or a model with no rows, is read in the directory the file is
/// in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFolder(PathBuf);

impl ModelFolder {
    /// The folder of the model whose file is `weights` and whose first row
    /// names `first_row`.
    #[must_use]
    pub fn new(weights: &Path, first_row: Option<&str>) -> Self {
        let in_repository = first_row
            .map(Path::new)
            .filter(|row| row.is_relative() && ends_with(weights, row));
        let folder = in_repository
            .and_then(|row| weights.ancestors().nth(row.components().count()))
            .or_else(|| weights.parent())
            .unwrap_or_else(|| Path::new(""));
        Self(folder.to_path_buf())
    }

    /// The folder of the model whose file is `weights` and whose rows are
    /// `rows`, in file order.
    #[must_use]
    pub fn of(weights: &Path, rows: &[ModelFile]) -> Self {
        Self::new(weights, rows.first().map(|row| row.file_path.as_str()))
    }

    /// Where the file `row` names is on disk. A row that holds an absolute
    /// path, as an image model's companion's does, is that path.
    #[must_use]
    pub fn file(&self, row: impl AsRef<Path>) -> PathBuf {
        self.0.join(row)
    }

    /// The folder itself.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(weights: &str, first_row: Option<&str>) -> PathBuf {
        ModelFolder::new(Path::new(weights), first_row)
            .path()
            .to_path_buf()
    }

    #[test]
    fn weights_at_the_repository_root_are_read_beside_the_file() {
        assert_eq!(
            folder("/models/o_r/X.Q8_0.gguf", Some("X.Q8_0.gguf")),
            Path::new("/models/o_r")
        );
    }

    #[test]
    fn weights_in_a_subdirectory_are_read_from_the_download_folder() {
        let weights = "/models/o_r/BF16/X-BF16-00001-of-00002.gguf";
        let folder = ModelFolder::new(Path::new(weights), Some("BF16/X-BF16-00001-of-00002.gguf"));

        assert_eq!(folder.path(), Path::new("/models/o_r"));
        assert_eq!(
            folder.file("BF16/X-BF16-00002-of-00002.gguf"),
            Path::new("/models/o_r/BF16/X-BF16-00002-of-00002.gguf")
        );
        assert_eq!(
            folder.file("mmproj-BF16.gguf"),
            Path::new("/models/o_r/mmproj-BF16.gguf")
        );
    }

    /// The disk kept the spelling of a folder the repository renamed by case
    /// alone, and the record has the new one.
    #[test]
    fn a_folder_spelled_in_another_case_is_the_row_s_folder() {
        assert_eq!(
            folder("/models/o_r/Q8_0/X.gguf", Some("q8_0/x.gguf")),
            Path::new("/models/o_r")
        );
        assert_eq!(
            folder("/models/o_r/Q4_0/X.gguf", Some("q8_0/X.gguf")),
            Path::new("/models/o_r/Q4_0")
        );
    }

    #[test]
    fn an_absolute_row_is_kept_as_it_is() {
        let folder = ModelFolder::new(Path::new("/models/o_r/BF16/X.gguf"), Some("BF16/X.gguf"));

        assert_eq!(
            folder.file("/models/other/vae.gguf"),
            Path::new("/models/other/vae.gguf")
        );
    }

    /// A file that does not end with the first row, an absolute first row,
    /// and no rows at all: the directory the file is in, as before.
    #[test]
    fn a_first_row_the_file_does_not_end_with_reads_beside_the_file() {
        assert_eq!(
            folder("/models/o_r/X.gguf", Some("BF16/X.gguf")),
            Path::new("/models/o_r")
        );
        assert_eq!(
            folder("/models/o_r/X.gguf", Some("/models/o_r/X.gguf")),
            Path::new("/models/o_r")
        );
        assert_eq!(folder("/models/o_r/X.gguf", None), Path::new("/models/o_r"));
        assert_eq!(
            folder("/models/o_r/BF16/X.gguf", Some("X.gguf")),
            Path::new("/models/o_r/BF16")
        );
    }

    /// Each role reads back as it is stored, a component's as its link
    /// stores it, and a word that is no role is refused.
    #[test]
    fn a_role_reads_back_as_it_is_stored() {
        for role in [
            ModelFileRole::Weights,
            ModelFileRole::Projector,
            ModelFileRole::Component(ComponentRole::Vae),
        ] {
            assert_eq!(role.as_str().parse::<ModelFileRole>(), Ok(role));
        }
        assert_eq!(ModelFileRole::Component(ComponentRole::Vae).as_str(), "vae");
        assert!("shard".parse::<ModelFileRole>().is_err());
    }

    #[test]
    fn rows_are_read_by_the_first_of_them() {
        let row = |index: i32, path: &str| ModelFile {
            model_id: 1,
            file_index: index,
            file_path: path.to_owned(),
            role: ModelFileRole::Weights,
            size: 1,
            sha256: "0".repeat(64),
        };
        let rows = [
            row(0, "BF16/X-00001-of-00002.gguf"),
            row(1, "mmproj-BF16.gguf"),
        ];

        let folder = ModelFolder::of(Path::new("/m/o_r/BF16/X-00001-of-00002.gguf"), &rows);

        assert_eq!(folder.path(), Path::new("/m/o_r"));
    }
}
