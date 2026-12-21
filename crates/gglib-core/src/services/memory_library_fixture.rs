//! A library kept in memory, for tests of what registers a model: its rows,
//! their links and the records of their files.
//!
//! It keeps and replaces what `gglib-db`'s `SQLite` repository does of a row
//! that is there, which that crate's own tests pin.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;

use super::model_links::resolved_or_literal;
use crate::domain::{Model, ModelFile, ModelFileRole, ModelRecords, NewModel};
use crate::ports::huggingface::hub_model_key;
use crate::ports::{ModelFilesRepositoryPort, ModelRepository, RepositoryError};

/// The rows and the records, and whether writes are refused.
#[derive(Debug, Default)]
struct Held {
    models: Vec<Model>,
    records: Vec<ModelFile>,
    last_id: i64,
    refuses: bool,
    /// Refuse reads of the records once a write has been made.
    goes_quiet: bool,
    written: bool,
}

/// A library in memory.
#[derive(Debug, Default)]
pub struct MemoryLibrary(Mutex<Held>);

/// What a refused read or write answers.
pub const REFUSED_WRITE: &str = "the table is gone";

impl MemoryLibrary {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Refuse every write from now on, or take them again.
    pub fn refuse_writes(&self, refuses: bool) {
        self.held().refuses = refuses;
    }

    /// Refuse to read the records after the next write.
    pub fn refuse_reads_after_a_write(&self, refuses: bool) {
        let mut held = self.held();
        held.goes_quiet = refuses;
        held.written = false;
    }

    /// Every record, in the order written.
    #[must_use]
    pub fn records(&self) -> Vec<ModelFile> {
        self.held().records.clone()
    }

    /// Every model, as stored.
    #[must_use]
    pub fn models(&self) -> Vec<Model> {
        self.held().models.clone()
    }
}

/// `model` written over `held`, or as a new row with `id`.
fn written(id: i64, model: &NewModel, key: String, held: Option<&Model>) -> Model {
    let mut stored = Model::stored(id, model);
    stored.model_key = key;
    stored.file_path = resolved_or_literal(&model.file_path);
    let Some(held) = held else {
        return stored;
    };
    let mut kept = held.clone();
    kept.model_key = stored.model_key;
    kept.file_path = stored.file_path;
    kept.projector_path = stored.projector_path.or(kept.projector_path);
    kept.image_family = stored.image_family.or(kept.image_family);
    kept.variant_label = stored.variant_label.or(kept.variant_label);
    kept.param_count_b = kept.param_count_b.or(stored.param_count_b);
    if stored.file_type.is_some() || stored.bits_per_weight.is_some() {
        kept.file_type = stored.file_type;
        kept.bits_per_weight = stored.bits_per_weight;
    }
    kept.context_length = stored.context_length.or(kept.context_length);
    kept.metadata.extend(stored.metadata);
    kept.capabilities = stored.capabilities;
    kept.inference_defaults = kept.inference_defaults.or(stored.inference_defaults);
    kept.defaults_origin = kept.defaults_origin.or(stored.defaults_origin);
    for link in stored.components {
        if !kept.components.iter().any(|held| held.role == link.role) {
            kept.components.push(link);
        }
    }
    kept.components.sort_by_key(|link| link.role);
    kept
}

#[async_trait]
impl ModelRepository for MemoryLibrary {
    async fn list(&self) -> Result<Vec<Model>, RepositoryError> {
        Ok(self.models())
    }

    async fn get_by_id(&self, id: i64) -> Result<Model, RepositoryError> {
        let found = self.models().into_iter().find(|model| model.id == id);
        found.ok_or_else(|| RepositoryError::NotFound(format!("id={id}")))
    }

    async fn get_by_name(&self, name: &str) -> Result<Model, RepositoryError> {
        let found = self.models().into_iter().find(|model| model.name == name);
        found.ok_or_else(|| RepositoryError::NotFound(format!("name={name}")))
    }

    async fn find_by_path(&self, path: &Path) -> Result<Option<Model>, RepositoryError> {
        let found = self.models().into_iter().find(|m| m.file_path == path);
        Ok(found)
    }

    async fn store(
        &self,
        model: &NewModel,
        row: Option<i64>,
        records: Option<&ModelRecords>,
    ) -> Result<Model, RepositoryError> {
        let mut library = self.held();
        if library.refuses {
            return Err(RepositoryError::Storage(REFUSED_WRITE.to_owned()));
        }
        let named = row.and_then(|id| library.models.iter().find(|m| m.id == id));
        if let (Some(id), None) = (row, named) {
            return Err(RepositoryError::NotFound(format!("id={id}")));
        }
        let weights = records.and_then(ModelRecords::first_weights);
        let key = match (&model.hf_repo_id, weights, named) {
            (Some(repo), Some(weights), _) => hub_model_key(repo, weights),
            (_, _, Some(named)) => named.model_key.clone(),
            _ => format!("local:{}", resolved_or_literal(&model.file_path).display()),
        };
        let holder = library.models.iter().find(|held| held.model_key == key);
        if let (Some(id), Some(holder)) = (row, holder)
            && holder.id != id
        {
            return Err(RepositoryError::AlreadyExists(holder.name.clone()));
        }
        let held = named.or(holder).cloned();
        let id = held.as_ref().map_or(library.last_id + 1, |held| held.id);
        let stored = written(id, model, key, held.as_ref());
        library.written = true;
        library.last_id = library.last_id.max(id);
        library.models.retain(|model| model.id != id);
        library.models.push(stored.clone());
        library.models.sort_by_key(|model| model.id);

        if let Some(records) = records {
            library.records.retain(|record| record.model_id != id);
            let linked = |path: &str, role| {
                let links = &stored.components;
                links
                    .iter()
                    .any(|l| l.role == role && l.path == Path::new(path))
            };
            for file in &records.files {
                let of_the_model = match file.role {
                    ModelFileRole::Component(role) => linked(&file.file_path, role),
                    ModelFileRole::Weights | ModelFileRole::Projector => true,
                };
                if of_the_model {
                    library.records.push(file.clone().of_model(id));
                }
            }
            for same in &records.same_file_elsewhere {
                for record in library.records.iter_mut().filter(|record| {
                    record.model_id == same.model_id && record.file_path == same.file_path
                }) {
                    record.size = same.size;
                    record.sha256.clone_from(&same.sha256);
                }
            }
        }
        drop(library);
        Ok(stored)
    }

    async fn update(&self, model: &Model) -> Result<(), RepositoryError> {
        let mut library = self.held();
        let stored = library
            .models
            .iter_mut()
            .find(|held| held.id == model.id)
            .map(|held| *held = model.clone());
        drop(library);
        stored.ok_or_else(|| RepositoryError::NotFound(format!("id={}", model.id)))
    }

    async fn delete(&self, id: i64) -> Result<(), RepositoryError> {
        let mut library = self.held();
        library.models.retain(|model| model.id != id);
        library.records.retain(|record| record.model_id != id);
        drop(library);
        Ok(())
    }
}

#[async_trait]
impl ModelFilesRepositoryPort for MemoryLibrary {
    async fn get_by_model_id(&self, model_id: i64) -> Result<Vec<ModelFile>, RepositoryError> {
        let held = self.held();
        if held.goes_quiet && held.written {
            return Err(RepositoryError::Storage(REFUSED_WRITE.to_owned()));
        }
        let mut records = held.records.clone();
        drop(held);
        records.retain(|record| record.model_id == model_id);
        records.sort_by_key(|record| record.file_index);
        Ok(records)
    }
}
