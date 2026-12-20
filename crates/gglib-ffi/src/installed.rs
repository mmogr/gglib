//! The models already on the device: their list, and removing one, files
//! and row.

use std::path::Path;

use gglib_core::domain::capability_tags::capabilities_of;
use gglib_core::domain::{LibraryModel, ListedModel, openai_model_ids};
use gglib_core::ports::{ModelFilesRepositoryPort, ModelRepository};
use gglib_core::services::{
    files_on_disk, remove_empty_folders, resident_bytes, total_model_bytes, used_by_none,
};

use crate::errors::GglibError;
use crate::verdict::{FitVerdict, ModelShape};

/// A model on the device.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct InstalledModel {
    /// Its id in the library, which [`crate::Library::remove`] takes.
    pub id: i64,
    /// Its name. Two quantizations of one model share it; the id tells them
    /// apart.
    pub name: String,
    /// What a served engine's model list calls it by, and what a chat
    /// request names it with: the name, or `name@QUANT` (`name@<id>`) when
    /// another model shares the name (#1648).
    pub listed_id: String,
    /// The label its type is shown by (`Q4_K_M`, `UD-Q4_K_XL`), when it has
    /// one: its download's label, unless that is only its file's name, else
    /// the type its header states. For showing, never for matching a
    /// repository's variant: [`Self::variant_label`] is that.
    pub quantization: Option<String>,
    /// The label its download asked the Hub for, as the repository's
    /// variant list calls it (`UD-Q4_K_XL`, or a one-file repository's
    /// whole file name), when it came from one: every download has one. An
    /// offer of [`Self::repo`] is this model when its label is this.
    pub variant_label: Option<String>,
    /// The Hugging Face repository it was downloaded from
    /// (`unsloth/Qwen3-8B-GGUF`), when it came from one.
    pub repo: Option<String>,
    /// The bytes its files take on the device: the weights, and a projector
    /// or companions it has.
    pub bytes: u64,
    /// The context it was trained for, when its header says.
    pub trained_ctx: Option<u64>,
    /// What it can do beyond chat, in the words a model list uses
    /// (`reasoning`, `vision` and so on).
    pub capabilities: Vec<String>,
    /// Whether it fits the device, at the budget the library holds.
    pub verdict: FitVerdict,
}

/// Every model in the library, in the library's order, judged at `budget`.
pub(crate) async fn installed(
    models: &dyn ModelRepository,
    budget: Option<u64>,
) -> Result<Vec<InstalledModel>, GglibError> {
    let models = models.list().await?;
    let listed_ids = openai_model_ids(&models.iter().map(ListedModel::from).collect::<Vec<_>>());
    Ok(models
        .into_iter()
        .zip(listed_ids)
        .map(|(model, listed_id)| {
            let weights = Some(total_model_bytes(&model.file_path));
            let (verdict, _) = ModelShape::of_model(&model).judge(weights, budget);
            let quantization = model.quant_label().map(str::to_owned);
            InstalledModel {
                id: model.id,
                bytes: resident_bytes(&model),
                trained_ctx: model.context_length,
                capabilities: capabilities_of(
                    &model.tags,
                    model.image_input(),
                    model.generates_images(),
                )
                .into_iter()
                .map(str::to_owned)
                .collect(),
                verdict,
                name: model.name,
                listed_id,
                quantization,
                variant_label: model.variant_label,
                repo: model.hf_repo_id,
            }
        })
        .collect())
}

/// Delete model `id`'s files, then its row.
///
/// Its files are its weights (every shard), the files its download recorded,
/// and its projector and companions, except a file another model also names.
/// Then each folder a file was in, up to `models_dir`, goes once it is empty.
/// A file already gone is no error, and a file that cannot be deleted stops
/// the removal before the row goes, so the model can be removed again.
pub(crate) async fn remove(
    models: &dyn ModelRepository,
    model_files: &dyn ModelFilesRepositoryPort,
    models_dir: &Path,
    id: i64,
) -> Result<(), GglibError> {
    let model = models.get_by_id(id).await?;
    let mut others = Vec::new();
    for other in models.list().await? {
        if other.id != id {
            let records = model_files.get_by_model_id(other.id).await?;
            others.push(LibraryModel {
                model: other,
                records,
            });
        }
    }
    let rows = model_files.get_by_model_id(id).await?;
    let own = files_on_disk(&model, &rows);
    let mut files = used_by_none(own.into_iter().map(|file| file.path).collect(), &others);
    files.sort();
    files.dedup();

    for file in &files {
        match std::fs::remove_file(file) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(GglibError::from_io(&error)),
        }
    }
    models.delete(id).await?;
    for file in &files {
        remove_empty_folders(file, models_dir);
    }
    Ok(())
}

#[cfg(test)]
#[path = "installed_tests.rs"]
mod tests;
