//! Model repository trait definition.
//!
//! This port defines the interface for model persistence operations.
//! Implementations must handle all storage details internally.

use std::path::Path;

use async_trait::async_trait;

use super::RepositoryError;
use crate::domain::{
    ListedModel, Model, ModelRecords, NewModel, resolve_listed_id, split_listed_id,
};

/// Repository for model persistence operations.
///
/// This trait defines CRUD operations for models. Implementations
/// are responsible for all storage details (SQL, filesystem, etc.).
///
/// # Design Rules
///
/// - No `sqlx` types in signatures
/// - CRUD-only: list, get, insert, update, delete
/// - Tags and search logic belong in `ModelService`, not here
/// - The one exception is [`ModelRepository::get_by_identifier`], a *provided*
///   method: identifier resolution is a lookup-key policy, and it lives here
///   precisely so that every facade over the repository shares one copy of it.
#[async_trait]
pub trait ModelRepository: Send + Sync {
    /// List all models in the repository.
    async fn list(&self) -> Result<Vec<Model>, RepositoryError>;

    /// Get a model by its database ID.
    ///
    /// Returns `Err(RepositoryError::NotFound)` if the model doesn't exist.
    async fn get_by_id(&self, id: i64) -> Result<Model, RepositoryError>;

    /// Get a model by its name.
    ///
    /// Returns `Err(RepositoryError::NotFound)` if no model with that name exists.
    async fn get_by_name(&self, name: &str) -> Result<Model, RepositoryError>;

    /// Every model named `name`, lowest id first; empty when there is none.
    ///
    /// Provided over [`Self::list`] so test doubles inherit it; a store that
    /// can ask for one name overrides it, as `SqliteModelRepository` does.
    async fn list_by_name(&self, name: &str) -> Result<Vec<Model>, RepositoryError> {
        let mut named: Vec<Model> = self
            .list()
            .await?
            .into_iter()
            .filter(|m| m.name == name)
            .collect();
        named.sort_by_key(|m| m.id);
        Ok(named)
    }

    /// Insert a new model into the repository, or update the existing row for
    /// the same model.
    ///
    /// **This upserts.** Registering the same model twice is not an error: it
    /// overwrites the mutable columns and returns the existing row, id
    /// included. That is deliberate — post-download registration has to be
    /// safe to retry, and a re-scan must not fail on what it already knows.
    ///
    /// It also means this method never reports a duplicate. A caller for whom
    /// "already there" *is* an error — an explicit "add this file to my
    /// library" rather than a registration — must ask [`Self::find_by_path`]
    /// first. `ModelService::import_from_file` does.
    ///
    /// This is [`Self::store`] with no row named and no records.
    async fn insert(&self, model: &NewModel) -> Result<Model, RepositoryError> {
        self.store(model, None, None).await
    }

    /// Write `model` with its component links and, when `records` is given,
    /// its file records and other models' records of the same files: all at
    /// once, or nothing. Answers the model as stored.
    ///
    /// It goes into row `row` when one is named, and otherwise into the row
    /// that holds its key, or a new one. An existing row keeps its id, its
    /// name, its tags, its settings, its parameter count when it has one and
    /// every link it holds; `model`'s projector, when it names one, is the
    /// exception. With no `records` the records the row has are left alone.
    ///
    /// A Hub model's key is made of its repository and its first weights
    /// record ([`hub_model_key`](super::huggingface::hub_model_key)); a row
    /// written without records keeps the key it has.
    ///
    /// # Errors
    ///
    /// [`RepositoryError::NotFound`] when `row` is named and is not there: a
    /// model removed meanwhile is not made again.
    /// [`RepositoryError::AlreadyExists`], naming the model, when another
    /// row holds the key.
    async fn store(
        &self,
        model: &NewModel,
        row: Option<i64>,
        records: Option<&ModelRecords>,
    ) -> Result<Model, RepositoryError>;

    /// Find the model registered under `path`, if there is one.
    ///
    /// `path` is matched against the form the implementation stores.
    ///
    /// An implementation that also stores a model's sibling shard paths must
    /// match those too: adding shard 2 of a group already in the library is
    /// the same duplicate as adding shard 1, and only shard 1's path lives in
    /// the primary path field. `SqliteModelRepository` in `gglib-db` does
    /// this; the test doubles in this workspace store no siblings and so match
    /// on the single path alone, which means a sharded duplicate is only
    /// observable in tests that use the real repository.
    ///
    /// Callers pass a path already resolved by
    /// [`canonical_model_path`](crate::paths::canonical_model_path); this
    /// method does not resolve it for them. That is the whole point of the
    /// split: resolution can fail, and a failure has to reach the caller as
    /// an error rather than decay into `Ok(None)`, which reads as "no
    /// duplicate" and silently reinstates the overwrite this lookup exists to
    /// prevent.
    ///
    /// Required rather than provided. A default body here would have to touch
    /// the filesystem, which `ports/` does not do (see the design rules in
    /// this module's README), and would scan the entire table per call in a
    /// trait that every test double inherits.
    async fn find_by_path(&self, path: &Path) -> Result<Option<Model>, RepositoryError>;

    /// Update an existing model.
    ///
    /// Returns `Err(RepositoryError::NotFound)` if the model doesn't exist.
    async fn update(&self, model: &Model) -> Result<(), RepositoryError>;

    /// Delete a model by its database ID.
    ///
    /// Returns `Err(RepositoryError::NotFound)` if the model doesn't exist.
    async fn delete(&self, id: i64) -> Result<(), RepositoryError>;

    /// Resolve a model by user-facing identifier: numeric database id first,
    /// then exact name, then a listed id, `name@QUANT` or `name@<id>`, as
    /// [`openai_model_ids`](crate::domain::openai_model_ids) writes one for a
    /// name two models share ([`resolve_listed_id`] reads it). A bare shared
    /// name is the model of that name with the lowest id, as it was before
    /// such names were listed apart.
    ///
    /// This is the **single lookup-key policy** for the workspace — every
    /// facade over a repository (`ModelService`, the `ModelCatalogPort`
    /// adapter) delegates here rather than choosing its own key. Before this
    /// existed the two disagreed: the service resolved ids, the catalog port
    /// did not, so the same string resolved differently depending on which
    /// pipeline a request travelled down.
    ///
    /// Provided rather than required so implementors and test doubles inherit
    /// it automatically.
    ///
    /// Returns `Ok(None)` when nothing matches. A storage failure on the id
    /// lookup propagates rather than silently falling through to the name
    /// lookup — only a genuine `NotFound` continues.
    async fn get_by_identifier(&self, identifier: &str) -> Result<Option<Model>, RepositoryError> {
        if let Ok(id) = identifier.parse::<i64>() {
            match self.get_by_id(id).await {
                Ok(model) => return Ok(Some(model)),
                Err(RepositoryError::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }
        match self.get_by_name(identifier).await {
            Ok(model) => return Ok(Some(model)),
            Err(RepositoryError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
        let Some((name, _)) = split_listed_id(identifier) else {
            return Ok(None);
        };
        let named = self.list_by_name(name).await?;
        let listed: Vec<ListedModel<'_>> = named.iter().map(ListedModel::from).collect();
        let Some(id) = resolve_listed_id(identifier, &listed) else {
            return Ok(None);
        };
        Ok(named.into_iter().find(|m| m.id == id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ModelCapabilities;
    use chrono::Utc;
    use std::collections::HashMap;
    use std::path::PathBuf;

    /// The single model these tests resolve: id 7, name "qwen3".
    fn model() -> Model {
        Model {
            components: Vec::new(),
            id: 7,
            name: "qwen3".to_string(),
            model_key: String::new(),
            file_path: PathBuf::from("/models/qwen3.gguf"),
            projector_path: None,
            param_count_b: Some(7.0),
            architecture: None,
            variant_label: None,
            file_type: None,
            bits_per_weight: None,
            context_length: None,
            expert_count: None,
            expert_used_count: None,
            expert_shared_count: None,
            metadata: HashMap::new(),
            added_at: Utc::now(),
            hf_repo_id: None,
            tags: vec![],
            capabilities: ModelCapabilities::default(),
            inference_defaults: None,
            defaults_origin: None,
            server_defaults: None,
            template_caps: None,
            benchmark_summary: None,
            image_family: None,
        }
    }

    /// Serves [`model`] and can be told to fail the id lookup with a storage
    /// error instead of `NotFound`.
    struct OneModelRepo {
        storage_error_on_id: bool,
    }

    #[async_trait]
    impl ModelRepository for OneModelRepo {
        async fn list(&self) -> Result<Vec<Model>, RepositoryError> {
            Ok(vec![model()])
        }

        async fn get_by_id(&self, id: i64) -> Result<Model, RepositoryError> {
            if self.storage_error_on_id {
                return Err(RepositoryError::Storage("disk on fire".into()));
            }
            if id == 7 {
                Ok(model())
            } else {
                Err(RepositoryError::NotFound(format!("id={id}")))
            }
        }

        async fn get_by_name(&self, name: &str) -> Result<Model, RepositoryError> {
            if name == "qwen3" {
                Ok(model())
            } else {
                Err(RepositoryError::NotFound(format!("name={name}")))
            }
        }

        async fn find_by_path(&self, path: &Path) -> Result<Option<Model>, RepositoryError> {
            Ok(self
                .list()
                .await?
                .into_iter()
                .find(|m| m.file_path.as_path() == path))
        }

        async fn store(
            &self,
            _model: &NewModel,
            _row: Option<i64>,
            _records: Option<&crate::domain::ModelRecords>,
        ) -> Result<Model, RepositoryError> {
            unimplemented!("not exercised by these tests")
        }

        async fn update(&self, _model: &Model) -> Result<(), RepositoryError> {
            unimplemented!("not exercised by these tests")
        }

        async fn delete(&self, _id: i64) -> Result<(), RepositoryError> {
            unimplemented!("not exercised by these tests")
        }
    }

    fn repo() -> OneModelRepo {
        OneModelRepo {
            storage_error_on_id: false,
        }
    }

    #[tokio::test]
    async fn resolves_a_numeric_identifier_by_id() {
        let found = repo().get_by_identifier("7").await.unwrap();
        assert_eq!(found.unwrap().name, "qwen3");
    }

    #[tokio::test]
    async fn resolves_a_non_numeric_identifier_by_name() {
        let found = repo().get_by_identifier("qwen3").await.unwrap();
        assert_eq!(found.unwrap().id, 7);
    }

    /// A numeric string that is not a known id must still get its name lookup
    /// — otherwise a model literally named "42" would be unreachable.
    #[tokio::test]
    async fn numeric_miss_falls_through_to_the_name_lookup() {
        assert!(repo().get_by_identifier("42").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn unknown_identifier_is_none_not_an_error() {
        assert!(repo().get_by_identifier("ghost").await.unwrap().is_none());
    }

    /// A listed id is read over the provided `list_by_name`, so a double that
    /// implements only `list` resolves it too.
    #[tokio::test]
    async fn a_listed_id_resolves_through_the_provided_list_by_name() {
        let found = repo().get_by_identifier("qwen3@7").await.unwrap();
        assert_eq!(found.unwrap().id, 7);
        assert!(repo().get_by_identifier("qwen3@8").await.unwrap().is_none());
        assert!(repo().get_by_identifier("llama@7").await.unwrap().is_none());
    }

    /// The fall-through is for `NotFound` only. A real storage failure must
    /// surface rather than being masked by a name lookup that happens to miss.
    #[tokio::test]
    async fn storage_failure_on_the_id_lookup_propagates() {
        let repo = OneModelRepo {
            storage_error_on_id: true,
        };
        let err = repo.get_by_identifier("7").await.unwrap_err();
        assert!(matches!(err, RepositoryError::Storage(_)));
    }
}
