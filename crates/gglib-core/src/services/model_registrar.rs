//! Model registrar service implementation.
//!
//! This service implements `ModelRegistrarPort` using the `ModelRepository`
//! and `GgufParserPort` dependencies. It's used by the download manager
//! to register completed downloads.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;

use super::model_components::{link_components, link_downloaded_components};
use super::model_files_on_disk::files_on_disk;
use super::model_import::fetch_published_sampling;
use super::model_links::resolved_or_literal;
use super::model_projector::{link_downloaded_projector, link_projector};
use super::{HfOrigin, ModelOrigin, build_new_model, header_facts};
use crate::domain::{Model, ModelFileRole, NewModelFile, SameFile};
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
    /// Store `download` as a model, link its projector and companions, and
    /// record each of its files.
    ///
    /// # Errors
    ///
    /// When the model or its file records cannot be written. A failure to
    /// write the records leaves the model's row, stored just before, with no
    /// file records; the next download of it writes them.
    async fn register_model(
        &self,
        download: &CompletedDownload,
    ) -> Result<RegisteredDownload, RepositoryError> {
        let file_path = download.db_path();

        // Parse GGUF metadata from the downloaded file. A file the reader
        // refuses is registered all the same, without the details its header
        // would have given: the reader may be stricter than llama.cpp. Its
        // words go back to the caller.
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

        // Best-effort, and deliberately before the row is built: a recipe the
        // author published is better evidence than the tag guess
        // `build_new_model` would otherwise write. Returns `None` for every
        // failure — gated repo, offline, nothing published — and the import
        // proceeds unchanged. See `fetch_published_sampling`.
        let published = match &self.hf_client {
            Some(client) => {
                fetch_published_sampling(
                    client.as_ref(),
                    &download.repo_id,
                    &download.commit_sha,
                    &download.hf_tags,
                )
                .await
            }
            None => None,
        };

        let origin = ModelOrigin::HuggingFace(HfOrigin {
            repo_id: &download.repo_id,
            commit_sha: &download.commit_sha,
            hf_tags: &download.hf_tags,
            variant_label: download.variant_label.clone(),
            file_paths: download.file_paths.as_deref(),
            published_sampling: published.as_ref(),
        });
        let mut model = build_new_model(
            file_path,
            gguf_metadata.as_ref(),
            self.gguf_parser.as_ref(),
            &origin,
            Utc::now(),
        );

        // A projector that fails the link's check leaves the model registered
        // without a link, and the reason goes back to the caller.
        let projector_refusal = link_downloaded_projector(
            self.model_repo.as_ref(),
            &mut model,
            download.projector_path.as_deref(),
            self.gguf_parser.as_ref(),
        )
        .await;

        // The companions an image model's download brought pass the check a
        // hand-made link passes; one refused, or one the model already holds
        // another file for, leaves the model registered without it.
        let component_refusals = link_downloaded_components(
            self.model_repo.as_ref(),
            &mut model,
            &download.components,
            self.gguf_parser.as_ref(),
        )
        .await;

        let registered = self.model_repo.insert(&model).await?;
        self.record_files(download, &registered).await?;

        Ok(RegisteredDownload {
            model: registered,
            metadata_refusal,
            projector_refusal,
            component_refusals,
        })
    }

    /// Record `download`, model `model_id`'s files fetched again at a newer
    /// revision, on the model the library holds, and answer it as stored.
    ///
    /// The model keeps its id, its row and every field its owner set: it is
    /// read afresh, and only its file, its revision and the time it was last
    /// checked are rewritten. A projector or a companion that came with the
    /// download is linked by the rule a registration links by: a model with
    /// no link gets one, and a link already held is kept. Each file's
    /// `model_files` record takes the download's size and SHA-256.
    ///
    /// # Errors
    ///
    /// When model `model_id` cannot be read or written, or its records
    /// cannot be. The records are written before the row: when they cannot
    /// be, the row keeps the commit it had.
    async fn upgrade_model(
        &self,
        model_id: i64,
        download: &CompletedDownload,
    ) -> Result<RegisteredDownload, RepositoryError> {
        let mut model = self.model_repo.get_by_id(model_id).await?;
        model.file_path = download.db_path().to_path_buf();
        model.hf_commit_sha = Some(download.commit_sha.clone());
        model.last_update_check = Some(Utc::now());

        // The new revision's files may be a new quantization of the same
        // name; what their headers say replaces what the old ones said.
        let parser = self.gguf_parser.as_ref();
        let gguf = parser.parse(&model.file_path).ok();
        let facts = header_facts(
            &model.file_path,
            gguf.as_ref(),
            download.file_paths.as_deref(),
            parser,
        );
        model.file_type = facts.file_type;
        model.bits_per_weight = facts.bits_per_weight;

        let projector_refusal = match download.projector_path.as_deref() {
            Some(projector) => {
                let held = model.projector_path.clone();
                link_projector(
                    held.as_deref(),
                    &mut model.projector_path,
                    projector,
                    parser,
                )
            }
            None => None,
        };
        let held = model.components.clone();
        let component_refusals = link_components(
            &held,
            model.image_family,
            &model.name,
            &mut model.components,
            &download.components,
            parser,
        );

        // The records first: a write of them that fails leaves the row and
        // its commit as they were, and a row write that fails after them
        // leaves records true of the files on disk.
        self.record_files(download, &model).await?;
        self.model_repo.update(&model).await?;

        Ok(RegisteredDownload {
            model,
            metadata_refusal: None,
            projector_refusal,
            component_refusals,
        })
    }
}

impl ModelRegistrar {
    /// Record each file of `download` for `registered`, with its role, size
    /// and SHA-256, in place of the records it had; and give every other
    /// model's record of the same file on disk the size and SHA-256 just
    /// verified, so a file two models share reads right on both. A companion
    /// the model was not linked to gets no record of its own, and still
    /// counts for the others: its file was just verified too.
    ///
    /// # Errors
    ///
    /// When the records cannot be read or written: nothing is written then,
    /// and the registration fails.
    async fn record_files(
        &self,
        download: &CompletedDownload,
        registered: &Model,
    ) -> Result<(), RepositoryError> {
        let mut files = Vec::new();
        let mut on_disk = Vec::new();
        for (file_index, entry) in download.hf_file_entries.iter().enumerate() {
            if let Some(path) = download.all_paths.get(file_index) {
                on_disk.push((path.clone(), entry.size, entry.sha256.clone()));
            }
            let Some(file_path) = model_file_path(download, registered, entry) else {
                continue;
            };
            let role = match entry.component {
                Some(component) => ModelFileRole::Component(component),
                None if entry.role.is_projector() => ModelFileRole::Projector,
                None => ModelFileRole::Weights,
            };
            files.push(NewModelFile {
                model_id: registered.id,
                file_index: i32::try_from(file_index).unwrap_or(i32::MAX),
                file_path,
                role,
                size: entry.size,
                sha256: entry.sha256.clone(),
            });
        }
        let same = self.same_file_elsewhere(registered.id, on_disk).await?;
        self.model_files_repo
            .record(registered.id, &files, &same)
            .await
    }

    /// Every other model's record of a file among `on_disk`, each a path
    /// with the size and SHA-256 it was just verified at, with that size and
    /// SHA-256. Which files each model uses is [`files_on_disk`]'s answer,
    /// read off the async threads.
    async fn same_file_elsewhere(
        &self,
        model_id: i64,
        on_disk: Vec<(std::path::PathBuf, u64, String)>,
    ) -> Result<Vec<SameFile>, RepositoryError> {
        let mut others = Vec::new();
        for other in self.model_repo.list().await? {
            if other.id != model_id {
                let records = self.model_files_repo.get_by_model_id(other.id).await?;
                others.push((other, records));
            }
        }
        if others.is_empty() {
            return Ok(Vec::new());
        }
        let matched = tokio::task::spawn_blocking(move || {
            let mine: Vec<_> = on_disk
                .into_iter()
                .map(|(path, size, sha256)| (resolved_or_literal(&path), size, sha256))
                .collect();
            let mut matched = Vec::new();
            for (other, records) in &others {
                for file in files_on_disk(other, records) {
                    let Some(file_path) = file.record else {
                        continue;
                    };
                    if let Some((_, size, sha256)) =
                        mine.iter().find(|(path, _, _)| *path == file.resolved)
                    {
                        matched.push(SameFile {
                            model_id: other.id,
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
        .map_err(|e| RepositoryError::Storage(format!("the files could not be compared: {e}")))?;
        Ok(matched)
    }
}

/// The path `entry`'s `model_files` record holds, or `None` when it gets
/// none.
///
/// The model's own files are recorded by their path in the repository, as
/// verification joins it to the model's folder. A companion lives in its own
/// repository's folder, so it is recorded by its absolute canonical path,
/// which that join keeps as it is, and only when the model is linked to the
/// very file the download brought: a companion the model was not linked to
/// is not one of its files.
fn model_file_path(
    download: &CompletedDownload,
    registered: &Model,
    entry: &crate::ports::ResolvedFile,
) -> Option<String> {
    let Some(role) = entry.component else {
        return Some(entry.path.clone());
    };
    let (_, downloaded) = download
        .components
        .iter()
        .find(|(downloaded_role, _)| *downloaded_role == role)?;
    let linked = registered
        .components
        .iter()
        .find(|link| link.role == role)?;
    (resolved_or_literal(downloaded) == linked.path)
        .then(|| linked.path.to_string_lossy().into_owned())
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
mod tests {
    use super::*;
    use crate::domain::{Model, NewModel};
    use crate::ports::NoopGgufParser;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// Mock model repository for testing.
    pub(super) struct MockModelRepo {
        models: Mutex<Vec<Model>>,
        next_id: Mutex<i64>,
    }

    impl MockModelRepo {
        pub(super) fn new() -> Self {
            Self {
                models: Mutex::new(Vec::new()),
                next_id: Mutex::new(1),
            }
        }
    }

    /// Keeps no record: every record is taken, and none is held.
    pub(super) struct NoRecords;

    #[async_trait]
    impl ModelFilesRepositoryPort for NoRecords {
        async fn record(
            &self,
            _model_id: i64,
            _files: &[NewModelFile],
            _same_file_elsewhere: &[SameFile],
        ) -> Result<(), RepositoryError> {
            Ok(())
        }
        async fn get_by_model_id(
            &self,
            _model_id: i64,
        ) -> Result<Vec<crate::domain::ModelFile>, RepositoryError> {
            Ok(Vec::new())
        }
    }

    #[async_trait]
    impl ModelRepository for MockModelRepo {
        async fn list(&self) -> Result<Vec<Model>, RepositoryError> {
            Ok(self.models.lock().unwrap().clone())
        }

        async fn get_by_id(&self, id: i64) -> Result<Model, RepositoryError> {
            self.models
                .lock()
                .unwrap()
                .iter()
                .find(|m| m.id == id)
                .cloned()
                .ok_or_else(|| RepositoryError::NotFound(format!("id={id}")))
        }

        async fn get_by_name(&self, name: &str) -> Result<Model, RepositoryError> {
            self.models
                .lock()
                .unwrap()
                .iter()
                .find(|m| m.name == name)
                .cloned()
                .ok_or_else(|| RepositoryError::NotFound(format!("name={name}")))
        }

        async fn find_by_path(
            &self,
            path: &std::path::Path,
        ) -> Result<Option<Model>, RepositoryError> {
            Ok(self
                .models
                .lock()
                .unwrap()
                .iter()
                .find(|m| m.file_path.as_path() == path)
                .cloned())
        }

        async fn insert(&self, model: &NewModel) -> Result<Model, RepositoryError> {
            let mut id = self.next_id.lock().unwrap();
            let persisted = Model::stored(*id, model);
            // Mirror the `SQLite` repository: a repeat registration of the
            // same file updates that row and keeps its id. This double models
            // registration-after-download, which is the very path the trait
            // doc cites as the reason `insert` upserts — a double that appends
            // contradicts the contract it exists to stand in for.
            let mut models = self.models.lock().unwrap();
            if let Some(index) = models
                .iter()
                .position(|m| m.file_path == persisted.file_path)
            {
                let mut updated = persisted.clone();
                updated.id = models[index].id;
                models[index] = updated.clone();
                drop(models);
                return Ok(updated);
            }
            *id += 1;
            drop(id);
            models.push(persisted.clone());
            drop(models);
            Ok(persisted)
        }

        async fn update(&self, model: &Model) -> Result<(), RepositoryError> {
            let mut models = self.models.lock().unwrap();
            let stored = models
                .iter_mut()
                .find(|held| held.id == model.id)
                .map(|held| *held = model.clone());
            drop(models);
            stored.ok_or_else(|| RepositoryError::NotFound(format!("id={}", model.id)))
        }

        async fn delete(&self, _id: i64) -> Result<(), RepositoryError> {
            Ok(())
        }
    }

    /// Refuses every record write.
    pub(super) struct RefusingRecords;

    #[async_trait]
    impl ModelFilesRepositoryPort for RefusingRecords {
        async fn record(
            &self,
            _model_id: i64,
            _files: &[NewModelFile],
            _same_file_elsewhere: &[SameFile],
        ) -> Result<(), RepositoryError> {
            Err(RepositoryError::Storage("the table is gone".to_owned()))
        }
        async fn get_by_model_id(
            &self,
            _model_id: i64,
        ) -> Result<Vec<crate::domain::ModelFile>, RepositoryError> {
            Ok(Vec::new())
        }
    }

    /// One `record` call: the model, its files, and the other models'
    /// records given their size and SHA-256.
    type Recorded = (i64, Vec<NewModelFile>, Vec<SameFile>);

    /// Holds `held`, another model's records, and keeps each `record` call.
    #[derive(Default)]
    struct SharedRecords {
        held: Vec<crate::domain::ModelFile>,
        recorded: Mutex<Vec<Recorded>>,
    }

    #[async_trait]
    impl ModelFilesRepositoryPort for SharedRecords {
        async fn record(
            &self,
            model_id: i64,
            files: &[NewModelFile],
            same_file_elsewhere: &[SameFile],
        ) -> Result<(), RepositoryError> {
            self.recorded.lock().unwrap().push((
                model_id,
                files.to_vec(),
                same_file_elsewhere.to_vec(),
            ));
            Ok(())
        }
        async fn get_by_model_id(
            &self,
            model_id: i64,
        ) -> Result<Vec<crate::domain::ModelFile>, RepositoryError> {
            Ok(self
                .held
                .iter()
                .filter(|record| record.model_id == model_id)
                .cloned()
                .collect())
        }
    }

    /// Two variants of one repository share its projector. The second's
    /// download records the projector with its size and SHA-256, and the
    /// first model's record of the same file on disk is given them too, in
    /// the same write.
    #[tokio::test]
    async fn a_file_another_model_records_takes_the_size_and_sha256_just_verified() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.Q4_K_M.gguf", "a.Q8_0.gguf", "mmproj.gguf"] {
            std::fs::write(dir.path().join(name), name).unwrap();
        }
        let repo = Arc::new(MockModelRepo::new());
        let first = repo
            .insert(&NewModel::new(
                "a".to_owned(),
                dir.path().join("a.Q4_K_M.gguf"),
                None,
                Utc::now(),
            ))
            .await
            .unwrap();
        let held = |index, path: &str, role| crate::domain::ModelFile {
            model_id: first.id,
            file_index: index,
            file_path: path.to_owned(),
            role,
            size: 1,
            sha256: "0".repeat(64),
        };
        let records = Arc::new(SharedRecords {
            held: vec![
                held(0, "a.Q4_K_M.gguf", ModelFileRole::Weights),
                held(1, "mmproj.gguf", ModelFileRole::Projector),
            ],
            ..SharedRecords::default()
        });
        let registrar =
            ModelRegistrar::new(repo.clone(), Arc::new(NoopGgufParser), records.clone());
        let weights = dir.path().join("a.Q8_0.gguf");
        let projector = crate::ports::ResolvedFile {
            sha256: "e".repeat(64),
            ..crate::ports::ResolvedFile::stand_in_projector("mmproj.gguf", 300)
        };
        let download = CompletedDownload {
            primary_path: weights.clone(),
            all_paths: vec![weights, dir.path().join("mmproj.gguf")],
            projector_path: None,
            components: vec![],
            variant_label: Some("Q8_0".to_owned()),
            repo_id: "owner/a-GGUF".to_string(),
            commit_sha: "1".repeat(40),
            is_sharded: false,
            file_paths: None,
            hf_tags: vec![],
            hf_file_entries: vec![
                crate::ports::ResolvedFile::stand_in("a.Q8_0.gguf", 7),
                projector,
            ],
        };

        let second = registrar.register_model(&download).await.unwrap().model;

        let recorded = records.recorded.lock().unwrap().clone();
        let [(model, files, same)] = recorded.as_slice() else {
            panic!("one write: {recorded:?}");
        };
        assert_eq!(*model, second.id);
        assert_eq!(files.len(), 2);
        assert_eq!(
            same,
            &[SameFile {
                model_id: first.id,
                file_path: "mmproj.gguf".to_owned(),
                size: 300,
                sha256: "e".repeat(64),
            }]
        );
    }

    /// A companion the new model is not linked to gets no record of its
    /// own, and another model's record of that file on disk still takes the
    /// size and SHA-256 the download just verified.
    #[tokio::test]
    async fn an_unlinked_companion_still_updates_another_models_record() {
        let dir = tempfile::tempdir().unwrap();
        let vae = dir.path().join("ae.safetensors");
        for path in [
            dir.path().join("a.gguf"),
            dir.path().join("b.gguf"),
            vae.clone(),
        ] {
            std::fs::write(&path, b"x").unwrap();
        }
        let vae_record = resolved_or_literal(&vae).to_string_lossy().into_owned();
        let repo = Arc::new(MockModelRepo::new());
        let first = repo
            .insert(&NewModel::new(
                "a".to_owned(),
                dir.path().join("a.gguf"),
                None,
                Utc::now(),
            ))
            .await
            .unwrap();
        let held = |index, path: &str, role| crate::domain::ModelFile {
            model_id: first.id,
            file_index: index,
            file_path: path.to_owned(),
            role,
            size: 1,
            sha256: "0".repeat(64),
        };
        let records = Arc::new(SharedRecords {
            held: vec![
                held(0, "a.gguf", ModelFileRole::Weights),
                held(
                    1,
                    &vae_record,
                    ModelFileRole::Component(crate::domain::ComponentRole::Vae),
                ),
            ],
            ..SharedRecords::default()
        });
        let registrar =
            ModelRegistrar::new(repo.clone(), Arc::new(NoopGgufParser), records.clone());
        let companion = crate::ports::ResolvedFile {
            sha256: "e".repeat(64),
            ..crate::ports::ResolvedFile::stand_in_companion(
                crate::domain::ComponentRole::Vae,
                "owner/vae",
                "ae.safetensors",
                300,
            )
        };
        let weights = dir.path().join("b.gguf");
        let download = CompletedDownload {
            primary_path: weights.clone(),
            all_paths: vec![weights, vae],
            projector_path: None,
            components: vec![],
            variant_label: Some("Q8_0".to_owned()),
            repo_id: "owner/b-GGUF".to_string(),
            commit_sha: "1".repeat(40),
            is_sharded: false,
            file_paths: None,
            hf_tags: vec![],
            hf_file_entries: vec![crate::ports::ResolvedFile::stand_in("b.gguf", 7), companion],
        };

        registrar.register_model(&download).await.unwrap();

        let recorded = records.recorded.lock().unwrap().clone();
        let [(_, files, same)] = recorded.as_slice() else {
            panic!("one write: {recorded:?}");
        };
        let own: Vec<_> = files.iter().map(|f| f.file_path.as_str()).collect();
        assert_eq!(own, ["b.gguf"], "the unlinked companion is not its file");
        assert_eq!(
            same,
            &[SameFile {
                model_id: first.id,
                file_path: vae_record,
                size: 300,
                sha256: "e".repeat(64),
            }]
        );
    }

    #[tokio::test]
    async fn test_register_model_basic() {
        let repo = Arc::new(MockModelRepo::new());
        let parser = Arc::new(NoopGgufParser);
        let registrar = ModelRegistrar::new(repo.clone(), parser, Arc::new(NoRecords));

        let download = CompletedDownload {
            primary_path: PathBuf::from("/models/test-model-q4_k_m.gguf"),
            all_paths: vec![PathBuf::from("/models/test-model-q4_k_m.gguf")],
            projector_path: None,
            components: vec![],
            variant_label: Some("Q4_K_M".to_owned()),
            repo_id: "test/model".to_string(),
            commit_sha: "abc123".to_string(),
            is_sharded: false,
            file_paths: None,
            hf_tags: vec![],
            hf_file_entries: vec![],
        };

        let result = registrar.register_model(&download).await;
        assert!(result.is_ok());

        let model = result.unwrap().model;
        assert_eq!(model.name, "model");
        assert_eq!(model.hf_repo_id, Some("test/model".to_string()));
        assert_eq!(model.hf_commit_sha, Some("abc123".to_string()));
        assert_eq!(model.variant_label.as_deref(), Some("Q4_K_M"));
        assert_eq!(
            model.file_type, None,
            "the label is never taken for the type"
        );
    }

    #[tokio::test]
    async fn test_register_sharded_model() {
        let repo = Arc::new(MockModelRepo::new());
        let parser = Arc::new(NoopGgufParser);
        let registrar = ModelRegistrar::new(repo.clone(), parser, Arc::new(NoRecords));

        let download = CompletedDownload {
            primary_path: PathBuf::from("/models/llama-00001-of-00004.gguf"),
            all_paths: vec![
                PathBuf::from("/models/llama-00001-of-00004.gguf"),
                PathBuf::from("/models/llama-00002-of-00004.gguf"),
                PathBuf::from("/models/llama-00003-of-00004.gguf"),
                PathBuf::from("/models/llama-00004-of-00004.gguf"),
            ],
            projector_path: None,
            components: vec![],
            variant_label: Some("Q8_0".to_owned()),
            repo_id: "test/llama".to_string(),
            commit_sha: "def456".to_string(),
            is_sharded: true,
            file_paths: None,
            hf_tags: vec![],
            hf_file_entries: vec![],
        };

        let result = registrar.register_model(&download).await;
        assert!(result.is_ok());

        let model = result.unwrap().model;
        assert_eq!(model.variant_label.as_deref(), Some("Q8_0"));
        assert_eq!(model.name, "llama");
    }
}
