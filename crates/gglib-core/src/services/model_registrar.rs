//! Model registrar service implementation.
//!
//! This service implements `ModelRegistrarPort` using the `ModelRepository`
//! and `GgufParserPort` dependencies. It's used by the download manager
//! to register completed downloads.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;

use super::model_components::link_components;
use super::model_files_on_disk::{files_on_disk, same_file};
use super::model_import::fetch_published_sampling;
use super::model_links::resolved_or_literal;
use super::model_projector::link_projector;
use super::{HfOrigin, ModelOrigin, build_new_model};
use crate::domain::{
    LibraryModel, Model, ModelFileRole, ModelRecords, NewModel, NewModelFile, SameFile,
    recorded_files,
};
use crate::ports::huggingface::HfClientPort;
use crate::ports::{
    CompletedDownload, GgufParserPort, ModelFilesRepositoryPort, ModelRegistrarPort,
    ModelRepository, RegisteredDownload, RepositoryError,
};

/// Implementation of the model registrar port.
///
/// This service composes over `ModelRepository` for persistence and
/// `GgufParserPort` for metadata extraction.
pub struct ModelRegistrar {
    /// Repository for persisting models.
    model_repo: Arc<dyn ModelRepository>,
    /// Parser for extracting GGUF metadata.
    gguf_parser: Arc<dyn GgufParserPort>,
    /// Repository for the records of each model's files.
    model_files_repo: Arc<dyn ModelFilesRepositoryPort>,
    /// Looks up the model author's published sampling recipe.
    ///
    /// Optional, and absent means "do not look" rather than "cannot register".
    /// A registrar without one applies the `reasoning` tag guess. That keeps
    /// the feature off in tests and in any embedding that has no HF client,
    /// without either having to know it exists.
    hf_client: Option<Arc<dyn HfClientPort>>,
}

impl ModelRegistrar {
    /// Create a new model registrar.
    ///
    /// # Arguments
    ///
    /// * `model_repo` - Repository for persisting models
    /// * `gguf_parser` - Parser for extracting GGUF metadata
    /// * `model_files_repo` - Repository for the records of each model's files
    pub fn new(
        model_repo: Arc<dyn ModelRepository>,
        gguf_parser: Arc<dyn GgufParserPort>,
        model_files_repo: Arc<dyn ModelFilesRepositoryPort>,
    ) -> Self {
        Self {
            model_repo,
            gguf_parser,
            model_files_repo,
            hf_client: None,
        }
    }

    /// Look up published sampling recipes at import, using `client`.
    ///
    /// A builder method rather than a fourth constructor parameter: only the
    /// application wiring has an HF client to give, and every other call site
    /// wants no lookup.
    #[must_use]
    pub fn with_hf_client(mut self, client: Arc<dyn HfClientPort>) -> Self {
        self.hf_client = Some(client);
        self
    }
}

#[async_trait]
impl ModelRegistrarPort for ModelRegistrar {
    async fn library(&self) -> Result<Vec<LibraryModel>, RepositoryError> {
        let mut library = Vec::new();
        for model in self.model_repo.list().await? {
            let records = self.model_files_repo.get_by_model_id(model.id).await?;
            library.push(LibraryModel { model, records });
        }
        Ok(library)
    }

    async fn register_model(
        &self,
        download: &CompletedDownload,
        into: Option<i64>,
    ) -> Result<RegisteredDownload, RepositoryError> {
        let library = self.library().await?;
        let held = match into {
            Some(id) => Some(
                library
                    .iter()
                    .find(|entry| entry.model.id == id)
                    .ok_or_else(|| RepositoryError::NotFound(format!("Model with ID {id}")))?,
            ),
            None => None,
        };

        // A file the reader refuses is registered all the same: the reader
        // may be stricter than llama.cpp.
        let file_path = download.db_path();
        let (gguf_metadata, metadata_refusal) = match self.gguf_parser.parse(file_path) {
            Ok(metadata) => (Some(metadata), None),
            Err(refused) => {
                tracing::warn!(
                    path = %file_path.display(),
                    reason = %refused,
                    "GGUF metadata not read - registering the model without it"
                );
                (None, Some(refused.to_string()))
            }
        };

        // Best effort: a recipe the author published is better evidence than
        // the tag guess. A model in the library has its settings already.
        let published = match &self.hf_client {
            Some(client) if held.is_none() => {
                fetch_published_sampling(
                    client.as_ref(),
                    &download.repo_id,
                    &download.commit_sha,
                    &download.hf_tags,
                )
                .await
            }
            _ => None,
        };

        let origin = ModelOrigin::HuggingFace(HfOrigin {
            repo_id: &download.repo_id,
            hf_tags: &download.hf_tags,
            variant_label: download.variant_label.clone(),
            file_paths: download.file_paths.as_deref(),
            published_sampling: published.as_ref(),
        });
        let parser = self.gguf_parser.as_ref();
        let mut model = build_new_model(
            file_path,
            gguf_metadata.as_ref(),
            parser,
            &origin,
            Utc::now(),
        );
        if let Some(held) = held {
            keep_what_the_header_does_not_change(&mut model, &held.model);
        }

        let projector_refusal = download.projector_path.as_deref().and_then(|projector| {
            let kept = held.and_then(|held| kept_projector(held, projector));
            link_projector(
                kept.as_deref(),
                &mut model.projector_path,
                projector,
                parser,
            )
        });
        let (held_links, held_family) = held.map_or((&[][..], None), |held| {
            (held.model.components.as_slice(), held.model.image_family)
        });
        let component_refusals = link_components(
            held_links,
            model.image_family.or(held_family),
            &model.name,
            &mut model.components,
            &download.components,
            parser,
        );

        let records = ModelRecords {
            files: own_records(download, held),
            same_file_elsewhere: same_file_elsewhere(download, into, library.clone()).await?,
        };
        let registered = self.model_repo.store(&model, into, Some(&records)).await?;

        Ok(RegisteredDownload {
            model: registered,
            metadata_refusal,
            projector_refusal,
            component_refusals,
        })
    }
}

/// Keep the capabilities and the context length of `held`, the model as the
/// library has it, where the header `model` was just read from says what
/// the stored one says.
///
/// Both start as what the header gave and can be set by hand since. A header
/// that says the same gives no reason to read them again, so an update that
/// fetches nothing changes neither. One that could not be read says nothing.
fn keep_what_the_header_does_not_change(model: &mut NewModel, held: &Model) {
    if model.metadata.is_empty() || says_the_same(model, held, gives_capabilities) {
        model.capabilities = held.capabilities;
    }
    if model.metadata.is_empty()
        || says_the_same(model, held, |key| key.ends_with("context_length"))
    {
        model.context_length = held.context_length;
    }
}

/// Whether the capabilities are read from the header's `key`.
fn gives_capabilities(key: &str) -> bool {
    matches!(
        key,
        "tokenizer.chat_template" | "general.name" | "general.architecture"
    )
}

/// Whether the headers of `model` and `held` have the same value for every
/// key that `concerns` picks, or neither has one.
fn says_the_same(model: &NewModel, held: &Model, concerns: fn(&str) -> bool) -> bool {
    let mut keys = model.metadata.keys().chain(held.metadata.keys());
    keys.all(|key| !concerns(key) || model.metadata.get(key) == held.metadata.get(key))
}

/// The projector link of `held` that `projector`, just downloaded for it,
/// does not replace.
///
/// A link to the file of the model's own projector record was made by a
/// download, and gives way to a file of another path: a download fetches the
/// recorded projector while the repository has it, so another path is its
/// successor. Any other link was made by hand, and stays.
fn kept_projector(held: &LibraryModel, projector: &Path) -> Option<PathBuf> {
    let linked = held.model.projector_path.clone()?;
    let recorded = recorded_files(&held.model, &held.records)
        .iter()
        .zip(&held.records)
        .filter(|(_, record)| record.role == ModelFileRole::Projector)
        .any(|(path, _)| resolved_or_literal(path) == resolved_or_literal(&linked));
    let succeeded = recorded && resolved_or_literal(projector) != resolved_or_literal(&linked);
    (!succeeded).then_some(linked)
}

/// The records of `download`'s files, and those of `held`'s components that
/// it did not bring, which are the model's files still.
///
/// The model's own files are recorded by their path in the repository, as
/// verification joins it to the model's folder. A companion lives in its own
/// repository's folder, so it is recorded by its canonical path, which that
/// join keeps as it is.
fn own_records(download: &CompletedDownload, held: Option<&LibraryModel>) -> Vec<NewModelFile> {
    let mut files: Vec<NewModelFile> = Vec::new();
    for (index, entry) in download.hf_file_entries.iter().enumerate() {
        let (file_path, role) = match entry.component {
            Some(component) => {
                let Some(path) = download.all_paths.get(index) else {
                    continue;
                };
                let path = resolved_or_literal(path).to_string_lossy().into_owned();
                (path, ModelFileRole::Component(component))
            }
            None if entry.role.is_projector() => (entry.path.clone(), ModelFileRole::Projector),
            None => (entry.path.clone(), ModelFileRole::Weights),
        };
        files.push(NewModelFile {
            file_index: 0,
            file_path,
            role,
            size: entry.size,
            sha256: entry.sha256.clone(),
        });
    }
    for record in held.into_iter().flat_map(|held| &held.records) {
        let component = matches!(record.role, ModelFileRole::Component(_));
        if component && !files.iter().any(|file| file.file_path == record.file_path) {
            files.push(NewModelFile {
                file_index: 0,
                file_path: record.file_path.clone(),
                role: record.role,
                size: record.size,
                sha256: record.sha256.clone(),
            });
        }
    }
    for (index, file) in files.iter_mut().enumerate() {
        file.file_index = i32::try_from(index).unwrap_or(i32::MAX);
    }
    files
}

/// Every record in `library`, but for model `model`'s, of a file `download`
/// brought, with the size and SHA-256 that file was just verified at: so a
/// file two models share reads right on both. Which files each model uses is
/// [`files_on_disk`]'s answer, read off the async threads.
async fn same_file_elsewhere(
    download: &CompletedDownload,
    model: Option<i64>,
    library: Vec<LibraryModel>,
) -> Result<Vec<SameFile>, RepositoryError> {
    let on_disk: Vec<(PathBuf, u64, String)> = download
        .all_paths
        .iter()
        .zip(&download.hf_file_entries)
        .map(|(path, entry)| (path.clone(), entry.size, entry.sha256.clone()))
        .collect();
    tokio::task::spawn_blocking(move || {
        let mut matched = Vec::new();
        for other in library.iter().filter(|other| Some(other.model.id) != model) {
            for file in files_on_disk(&other.model, &other.records) {
                let Some(file_path) = file.record else {
                    continue;
                };
                let verified = on_disk
                    .iter()
                    .find(|(path, _, _)| same_file(path, &file.path) == Some(true));
                if let Some((_, size, sha256)) = verified {
                    matched.push(SameFile {
                        model_id: other.model.id,
                        file_path,
                        size: *size,
                        sha256: sha256.clone(),
                    });
                }
            }
        }
        matched
    })
    .await
    .map_err(|e| RepositoryError::Storage(format!("the files could not be compared: {e}")))
}

#[cfg(test)]
#[path = "model_registrar_metadata_tests.rs"]
mod metadata_tests;

#[cfg(test)]
#[path = "model_registrar_projector_tests.rs"]
mod projector_tests;

#[cfg(test)]
#[path = "model_registrar_components_tests.rs"]
mod components_tests;

#[cfg(test)]
#[path = "model_registrar_upgrade_tests.rs"]
mod upgrade_tests;

#[cfg(test)]
#[path = "model_registrar_tests.rs"]
mod tests;
