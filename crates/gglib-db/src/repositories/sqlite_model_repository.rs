//! `SQLite` implementation of the `ModelRepository` trait.

use async_trait::async_trait;
use sqlx::SqlitePool;
use std::path::Path;

use gglib_core::domain::{ImageFamily, ModelCapabilities, ModelRecords};
use gglib_core::ports::huggingface::hub_model_key;
use gglib_core::services::first_shard_path;
use gglib_core::{Model, ModelRepository, NewModel, RepositoryError};

use super::model_component_rows;
use super::model_file_rows;
use super::row_mappers::{
    BENCHMARK_SUMMARY_COLUMNS, MODEL_SELECT_COLUMNS, context_length_column,
    normalized_file_path_string, row_to_model,
};

/// The key `model` is stored under when its row holds `held`, or no row does.
///
/// For a model from the Hub: `hf:<repo_id>#<variant>` ([`hub_model_key`]),
/// its repository and the path of `weights`, its first weights record there,
/// less the shard's index. So the same variant downloaded again finds its
/// row whatever it is labelled, and two variants of one repository are two
/// models. Written with no records, a row keeps the key it has.
///
/// For any other model: `local:<file_path_hash>`. The local key hashes the
/// *canonical* path — the very value bound to the `file_path` column —
/// rather than the raw path it was handed. A key over the raw path disagrees
/// with the column: `gglib model add model.gguf`, run in two directories
/// over two different files, gives one key and two stored paths, and the
/// two are merged under the first model's `name`, `param_count_b` and
/// `architecture`.
///
/// It hashes a [`Path`], not the `String`, and that is load-bearing rather
/// than stylistic. `Path`'s `Hash` is defined over components while `str`'s
/// is defined over bytes, so the two disagree for a path they both consider
/// identical. Hashing the string would move the key of *every* local row
/// already in a user's library.
///
/// `canonical_path` is the already-resolved string the caller is about to bind
/// to `file_path`, passed in rather than recomputed. Resolving is a blocking
/// syscall and this runs inside an async write; taking it as an argument
/// also makes it impossible for the key and the column to be derived from two
/// different resolutions of the same path.
fn compute_model_key(
    model: &NewModel,
    canonical_path: &str,
    weights: Option<&str>,
    held: Option<String>,
) -> String {
    match (&model.hf_repo_id, weights) {
        (Some(repo), Some(weights)) => hub_model_key(repo, weights),
        _ => held.unwrap_or_else(|| local_model_key_for(canonical_path)),
    }
}

/// The `local:` key for an already-canonical path string.
fn local_model_key_for(canonical_path: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    Path::new(canonical_path).hash(&mut hasher);
    format!("local:{:x}", hasher.finish())
}

/// `SQLite` implementation of the `ModelRepository` trait.
///
/// This struct holds a connection pool and implements all CRUD operations
/// for models using `SQLite`.
pub struct SqliteModelRepository {
    pool: SqlitePool,
}

impl SqliteModelRepository {
    /// Create a new `SQLite` model repository.
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// `model` with the components its rows link.
    async fn with_components(&self, mut model: Model) -> Result<Model, RepositoryError> {
        model.components = model_component_rows::of_model(&self.pool, model.id).await?;
        Ok(model)
    }

    /// Get a reference to the underlying pool (for testing only).
    #[cfg(test)]
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }
}

/// The statement every registration writes a row by: a new one, or the row
/// of the id bound first. What a registration keeps of a row that is there
/// and what it replaces is said beside each column; a name, its tags and its
/// `server_defaults` are never replaced.
const UPSERT_MODEL: &str = concat!(
    r"INSERT INTO models (
        id, name, file_path, projector_path, param_count_b, architecture,
        variant_label, file_type, bits_per_weight, context_length, expert_count, expert_used_count, expert_shared_count,
        metadata, added_at, hf_repo_id, tags, model_key, capabilities, inference_defaults, defaults_origin, server_defaults, image_family
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(id) DO UPDATE SET
        model_key = excluded.model_key,
        file_path = excluded.file_path,
        projector_path = COALESCE(excluded.projector_path, models.projector_path),
        -- Coalesced as the projector is: a re-registration whose
        -- table read no family never erases the one stored.
        image_family = COALESCE(excluded.image_family, models.image_family),
        variant_label = COALESCE(excluded.variant_label, models.variant_label),
        -- The stored count first: it may be its owner's, and a
        -- re-registration fills it only where it is unknown.
        param_count_b = COALESCE(models.param_count_b, excluded.param_count_b),
        file_type = IIF(excluded.file_type IS NULL AND excluded.bits_per_weight IS NULL, models.file_type, excluded.file_type),
        bits_per_weight = IIF(excluded.file_type IS NULL AND excluded.bits_per_weight IS NULL, models.bits_per_weight, excluded.bits_per_weight),
        context_length = COALESCE(excluded.context_length, models.context_length),
        expert_count = COALESCE(excluded.expert_count, models.expert_count),
        expert_used_count = COALESCE(excluded.expert_used_count, models.expert_used_count),
        expert_shared_count = COALESCE(excluded.expert_shared_count, models.expert_shared_count),
        -- Merged, not assigned: each key the file's header has is read
        -- afresh, so `--reimport` refreshes it, and a key only the owner
        -- added (`model update --metadata`) stays. An empty map, from a
        -- download whose header the reader refused, changes nothing.
        metadata = json_patch(COALESCE(models.metadata, '{}'), excluded.metadata),
        -- Re-guessed, but for the tool bit (the two binds after the
        -- values) when the row holds llama-server's own answer,
        -- `template_caps.supports_tool_calls` (ADR 0007): the bit is that
        -- answer, or the owner's setting since, and a guess undoes both.
        capabilities = IIF(",
    holds_engine_tool_answer!(),
    r",
            (excluded.capabilities & ~?) | (COALESCE(models.capabilities, 0) & ?),
            excluded.capabilities
        ),
        inference_defaults = COALESCE(models.inference_defaults, excluded.inference_defaults),
        defaults_origin = COALESCE(models.defaults_origin, excluded.defaults_origin)
    "
);

#[async_trait]
impl ModelRepository for SqliteModelRepository {
    async fn list(&self) -> Result<Vec<Model>, RepositoryError> {
        // Include benchmark summary via LEFT JOIN so model cards can show
        // speed badges without a separate round-trip.
        let query = format!(
            "SELECT {MODEL_SELECT_COLUMNS}, {BENCHMARK_SUMMARY_COLUMNS} FROM models \
             LEFT JOIN model_benchmark_summaries s ON s.model_id = models.id \
             ORDER BY models.added_at DESC"
        );

        let rows = sqlx::query(&query)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?;

        let mut components = model_component_rows::by_model(&self.pool).await?;
        rows.iter()
            .map(|row| {
                let mut model = row_to_model(row)?;
                model.components = components.remove(&model.id).unwrap_or_default();
                Ok(model)
            })
            .collect()
    }

    async fn get_by_id(&self, id: i64) -> Result<Model, RepositoryError> {
        let query = format!("SELECT {MODEL_SELECT_COLUMNS} FROM models WHERE id = ?");

        let row = sqlx::query(&query)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?
            .ok_or_else(|| RepositoryError::NotFound(format!("Model with ID {id}")))?;

        self.with_components(row_to_model(&row)?).await
    }

    async fn get_by_name(&self, name: &str) -> Result<Model, RepositoryError> {
        // ORDER BY id makes resolution deterministic when two rows share a
        // name (e.g. two quants of the same repo, or two repos that declare
        // the same general.name) instead of depending on SQLite storage order.
        let query = format!(
            "SELECT {MODEL_SELECT_COLUMNS} FROM models WHERE name = ? ORDER BY models.id LIMIT 1"
        );

        let row = sqlx::query(&query)
            .bind(name)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?
            .ok_or_else(|| RepositoryError::NotFound(format!("Model with name '{name}'")))?;

        self.with_components(row_to_model(&row)?).await
    }

    async fn list_by_name(&self, name: &str) -> Result<Vec<Model>, RepositoryError> {
        let query =
            format!("SELECT {MODEL_SELECT_COLUMNS} FROM models WHERE name = ? ORDER BY models.id");

        let rows = sqlx::query(&query)
            .bind(name)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?;

        let mut named = Vec::with_capacity(rows.len());
        for row in &rows {
            named.push(self.with_components(row_to_model(row)?).await?);
        }
        Ok(named)
    }

    async fn find_by_path(&self, path: &Path) -> Result<Option<Model>, RepositoryError> {
        // `path` arrives already resolved, and `file_path` was normalised
        // through the same function on write, so this is a plain equality
        // test rather than a scan that re-resolves every row, which keeps a
        // blocking `canonicalize` syscall per library row out of an async fn.
        //
        // The second arm catches a sharded model's later shards: a split
        // model's row holds its first shard, and shard 2 of it is the same
        // model, found by the first shard's name ([`first_shard_path`]).
        // The exact path is preferred when both match.
        let exact = path.to_string_lossy().into_owned();
        let first = first_shard_path(path).map_or_else(
            || exact.clone(),
            |first| first.to_string_lossy().into_owned(),
        );
        let query = format!(
            "SELECT {MODEL_SELECT_COLUMNS} FROM models \
             WHERE models.file_path IN (?1, ?2) \
             ORDER BY models.file_path = ?1 DESC, models.id LIMIT 1"
        );

        let row = sqlx::query(&query)
            .bind(&exact)
            .bind(&first)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?;

        match row {
            Some(row) => Ok(Some(self.with_components(row_to_model(&row)?).await?)),
            None => Ok(None),
        }
    }

    /// A re-registration whose header gave its type or its bits per weight
    /// replaces both, so an old type is never paired with new bits; one that
    /// gave neither keeps the pair stored.
    async fn store(
        &self,
        model: &NewModel,
        row: Option<i64>,
        records: Option<&ModelRecords>,
    ) -> Result<Model, RepositoryError> {
        let metadata_json = serde_json::to_string(&model.metadata)
            .map_err(|e| RepositoryError::Serialization(e.to_string()))?;

        let file_path_string = normalized_file_path_string(&model.file_path);

        let tags_json = serde_json::to_string(&model.tags).unwrap_or_else(|_| "[]".to_string());

        // Serialize inference_defaults if present
        let inference_defaults_json = model
            .inference_defaults
            .as_ref()
            .and_then(|cfg| serde_json::to_string(cfg).ok());

        // Serialize defaults_origin if present
        let defaults_origin_str = model.defaults_origin.map(|o| o.to_string());

        // Serialize server_defaults if present
        let server_defaults_json = model
            .server_defaults
            .as_ref()
            .and_then(|cfg| serde_json::to_string(cfg).ok());

        // The bit the upsert keeps when the row holds llama-server's answer.
        let tool_bit = i64::from(ModelCapabilities::SUPPORTS_TOOL_CALLS.bits());

        // The row, its links, its records and the read back are one
        // transaction.
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?;

        let held_key = match row {
            Some(id) => Some(held_row(&mut tx, id).await?.model_key),
            None => None,
        };
        let weights = records.and_then(ModelRecords::first_weights);
        let model_key = compute_model_key(model, &file_path_string, weights, held_key);
        let holder: Option<(i64, String)> =
            sqlx::query_as("SELECT id, name FROM models WHERE model_key = ?")
                .bind(&model_key)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| RepositoryError::Storage(e.to_string()))?;
        let row = match (row, holder) {
            (Some(row), Some((id, name))) if id != row => {
                return Err(RepositoryError::AlreadyExists(format!(
                    "the library already holds these files as \"{name}\" (ID {id})"
                )));
            }
            (Some(row), _) => Some(row),
            (None, holder) => holder.map(|(id, _)| id),
        };

        // The row's own id is bound when it has one, so an update takes no id
        // from the sequence.
        let written = sqlx::query(UPSERT_MODEL)
            .bind(row)
            .bind(&model.name)
            .bind(&file_path_string)
            .bind(
                model
                    .projector_path
                    .as_deref()
                    .map(normalized_file_path_string),
            )
            .bind(model.param_count_b)
            .bind(&model.architecture)
            .bind(&model.variant_label)
            .bind(model.file_type.map(|file_type| i64::from(file_type.0)))
            .bind(model.bits_per_weight)
            .bind(model.context_length.map(context_length_column))
            .bind(model.expert_count.map(i64::from))
            .bind(model.expert_used_count.map(i64::from))
            .bind(model.expert_shared_count.map(i64::from))
            .bind(&metadata_json)
            .bind(model.added_at.to_string())
            .bind(&model.hf_repo_id)
            .bind(&tags_json)
            .bind(&model_key)
            .bind(i64::from(model.capabilities.bits()))
            .bind(&inference_defaults_json)
            .bind(&defaults_origin_str)
            .bind(&server_defaults_json)
            .bind(model.image_family.map(ImageFamily::as_str))
            .bind(tool_bit)
            .bind(tool_bit)
            .execute(&mut *tx)
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?;

        let id = row.unwrap_or_else(|| written.last_insert_rowid());
        model_component_rows::insert_keeping(&mut tx, id, &model.components).await?;
        if let Some(records) = records {
            model_file_rows::replace(&mut tx, id, records).await?;
        }
        // Read here too, so nothing can fail once the registration stands.
        let mut stored = held_row(&mut tx, id).await?;
        stored.components = model_component_rows::of_model(&mut *tx, id).await?;
        tx.commit()
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?;
        Ok(stored)
    }

    /// Five of the columns read leniently, `inference_defaults`,
    /// `defaults_origin`, `server_defaults`, `template_caps` and
    /// `image_family`, keep their stored text unless the edit changes their
    /// value, so text this build cannot read survives an edit to another
    /// field. Clearing such a value keeps it too; it already reads as none.
    /// `capabilities`, the sixth, is written whole, so bits this build
    /// doesn't know are dropped. Every other column is written as the model
    /// holds it.
    async fn update(&self, model: &Model) -> Result<(), RepositoryError> {
        let metadata_json = serde_json::to_string(&model.metadata)
            .map_err(|e| RepositoryError::Serialization(e.to_string()))?;

        let tags_json = serde_json::to_string(&model.tags)
            .map_err(|e| RepositoryError::Serialization(e.to_string()))?;

        let inference_defaults_json = model
            .inference_defaults
            .as_ref()
            .and_then(|cfg| serde_json::to_string(cfg).ok());

        let defaults_origin_str = model.defaults_origin.map(|o| o.to_string());

        let server_defaults_json = model
            .server_defaults
            .as_ref()
            .and_then(|cfg| serde_json::to_string(cfg).ok());

        // Written by `update` only: `store` takes a `NewModel`, which has no
        // caps to carry — the observation exists only after a launch (ADR
        // 0007), and the upsert leaves the stored column alone so a re-import
        // cannot erase what a launch recorded.
        let template_caps_json = model
            .template_caps
            .as_ref()
            .and_then(|caps| serde_json::to_string(caps).ok());

        // The row and its components change together or not at all, and the
        // row read here is the one written.
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?;
        let held = held_row(&mut tx, model.id).await?;
        let defaults_changed = model.inference_defaults != held.inference_defaults;
        sqlx::query(
            "UPDATE models SET name = ?, file_path = ?, projector_path = ?, param_count_b = ?, architecture = ?, variant_label = ?, file_type = ?, bits_per_weight = ?, context_length = ?, metadata = ?, hf_repo_id = ?, tags = ?, capabilities = ?, inference_defaults = IIF(?, ?, inference_defaults), defaults_origin = IIF(?, ?, defaults_origin), server_defaults = IIF(?, ?, server_defaults), template_caps = IIF(?, ?, template_caps), image_family = IIF(?, ?, image_family) WHERE id = ?"
        )
            .bind(&model.name)
            // Normalised exactly as `store` does. `find_by_path` is a plain
            // equality test against this column, so a writer that stores an
            // unresolved path here silently makes the row unfindable — and
            // `PATCH /api/models/{id}` reaches this with a caller-supplied
            // `file_path`.
            .bind(normalized_file_path_string(&model.file_path))
            .bind(model.projector_path.as_deref().map(normalized_file_path_string))
            .bind(model.param_count_b)
            .bind(&model.architecture)
            .bind(&model.variant_label)
            .bind(model.file_type.map(|file_type| i64::from(file_type.0)))
            .bind(model.bits_per_weight)
            .bind(model.context_length.map(context_length_column))
            .bind(&metadata_json)
            .bind(&model.hf_repo_id)
            .bind(&tags_json)
            .bind(i64::from(model.capabilities.bits()))
            .bind(defaults_changed)
            .bind(&inference_defaults_json)
            // The origin is written with its defaults, so new defaults never
            // sit beside an origin stored for the old ones.
            .bind(defaults_changed || model.defaults_origin != held.defaults_origin)
            .bind(&defaults_origin_str)
            .bind(model.server_defaults != held.server_defaults)
            .bind(&server_defaults_json)
            .bind(model.template_caps != held.template_caps)
            .bind(&template_caps_json)
            .bind(model.image_family != held.image_family)
            .bind(model.image_family.map(ImageFamily::as_str))
            .bind(model.id)
            .execute(&mut *tx)
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?;

        model_component_rows::replace(&mut tx, model.id, &model.components).await?;
        tx.commit()
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))
    }

    async fn delete(&self, id: i64) -> Result<(), RepositoryError> {
        let result = sqlx::query("DELETE FROM models WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| RepositoryError::Storage(e.to_string()))?;

        if result.rows_affected() == 0 {
            return Err(RepositoryError::NotFound(format!("Model with ID {id}")));
        }

        Ok(())
    }
}

/// The row `id` as it is on a write's transaction.
async fn held_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: i64,
) -> Result<Model, RepositoryError> {
    let row = sqlx::query(&format!(
        "SELECT {MODEL_SELECT_COLUMNS} FROM models WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| RepositoryError::Storage(e.to_string()))?
    .ok_or_else(|| RepositoryError::NotFound(format!("Model with ID {id}")))?;
    row_to_model(&row)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use chrono::Utc;
    use gglib_core::domain::{ModelFileRole, NewModelFile};
    use gglib_core::{NewModel, RepositoryError};

    use crate::setup::setup_test_database;

    use super::*;

    // ── Helpers ───────────────────────────────────────────────────────────────

    /// Return a minimal valid [`NewModel`] with a unique-by-`name` path so each
    /// test has an independent model key.
    fn make_model(name: &str) -> NewModel {
        NewModel::new(
            name.to_string(),
            PathBuf::from(format!("/models/{name}.gguf")),
            Some(7.0),
            Utc::now(),
        )
    }

    async fn repo() -> SqliteModelRepository {
        let pool = setup_test_database().await.expect("setup_test_database");
        SqliteModelRepository::new(pool)
    }

    // ── Tests ─────────────────────────────────────────────────────────────────

    /// `name` downloaded from `owner/zeta-GGUF`, labelled `label`, its first
    /// file at `path` there.
    fn downloaded(name: &str, label: &str, path: &str) -> (NewModel, ModelRecords) {
        let mut model = NewModel::new(
            name.to_owned(),
            PathBuf::from("/models/owner_zeta-GGUF").join(path),
            Some(7.0),
            Utc::now(),
        );
        model.hf_repo_id = Some("owner/zeta-GGUF".to_owned());
        model.variant_label = Some(label.to_owned());
        let records = ModelRecords {
            files: vec![NewModelFile {
                file_index: 0,
                file_path: path.to_owned(),
                role: ModelFileRole::Weights,
                size: 1,
                sha256: "0".repeat(64),
            }],
            ..ModelRecords::default()
        };
        (model, records)
    }

    /// `repo` with `downloaded` registered, in `row` when one is named.
    async fn register(
        repo: &SqliteModelRepository,
        downloaded: (NewModel, ModelRecords),
        row: Option<i64>,
    ) -> Result<Model, RepositoryError> {
        let (model, records) = downloaded;
        repo.store(&model, row, Some(&records)).await
    }

    /// A model's key is its repository and its files: the same variant
    /// downloaded again is its one row, whatever it is labelled by then.
    #[tokio::test]
    async fn a_hub_model_is_keyed_by_its_repository_and_its_files() {
        let repo = repo().await;

        let first = register(
            &repo,
            downloaded("Zeta", "zeta-Q8_0", "zeta-Q8_0.gguf"),
            None,
        )
        .await
        .unwrap();
        let again = register(&repo, downloaded("Again", "Q8_0", "zeta-Q8_0.gguf"), None)
            .await
            .unwrap();

        assert_eq!(first.model_key, "hf:owner/zeta-GGUF#zeta-Q8_0");
        assert_eq!(again.model_key, first.model_key);
        assert_eq!((again.id, again.name.as_str()), (first.id, "Zeta"));
        assert_eq!(again.variant_label.as_deref(), Some("Q8_0"));
        assert_eq!(repo.list().await.unwrap().len(), 1);
    }

    /// `X.gguf` and a split `X` in one repository are two models, and so are
    /// two variants whose files share a name in two folders.
    #[tokio::test]
    async fn variants_of_other_files_are_other_rows() {
        let repo = repo().await;
        let mut ids = Vec::new();
        for path in [
            "X.gguf",
            "X-00001-of-00002.gguf",
            "X-00001-of-00003.gguf",
            "a/zeta.gguf",
            "b/zeta.gguf",
        ] {
            // One label for all of them: it tells none from another.
            let row = register(&repo, downloaded("Zeta", "X", path), None).await;
            ids.push(row.unwrap().id);
        }

        ids.dedup();
        assert_eq!(ids.len(), 5);
        assert_eq!(repo.list().await.unwrap().len(), 5);
    }

    /// An update's new files give the row it names a new key, and the row
    /// keeps its id, its name and its tags.
    #[tokio::test]
    async fn a_row_named_takes_the_new_files_key_and_keeps_its_own() {
        let repo = repo().await;
        let (mut model, records) = downloaded("Zeta", "X", "X.gguf");
        model.tags = vec!["mine".to_owned()];
        let id = repo.store(&model, None, Some(&records)).await.unwrap().id;

        let (mut split, records) = downloaded("Other", "X", "X-00001-of-00002.gguf");
        split.tags = vec!["detected".to_owned()];
        let updated = repo.store(&split, Some(id), Some(&records)).await.unwrap();

        assert_eq!((updated.id, updated.name.as_str()), (id, "Zeta"));
        assert_eq!(updated.tags, ["mine"]);
        assert_eq!(updated.model_key, "hf:owner/zeta-GGUF#X-of-00002");
        assert_eq!(repo.list().await.unwrap().len(), 1);
    }

    /// Another row that holds the files is named, and neither changes.
    #[tokio::test]
    async fn files_another_row_holds_are_refused_and_nothing_moves() {
        let repo = repo().await;
        let first = register(&repo, downloaded("Here", "old", "old.gguf"), None)
            .await
            .unwrap();
        register(&repo, downloaded("Holder", "Q8_0", "new.gguf"), None)
            .await
            .unwrap();

        let refused = register(
            &repo,
            downloaded("Here", "Q8_0", "new.gguf"),
            Some(first.id),
        )
        .await;

        assert!(
            matches!(&refused, Err(RepositoryError::AlreadyExists(why))
                if why == "the library already holds these files as \"Holder\" (ID 2)"),
            "{refused:?}"
        );
        let kept = repo.get_by_id(first.id).await.unwrap();
        assert_eq!(kept.variant_label.as_deref(), Some("old"));
        assert_eq!(kept.model_key, "hf:owner/zeta-GGUF#old");
    }

    /// A row that is gone is not made again.
    #[tokio::test]
    async fn a_named_row_that_is_gone_is_not_found_and_not_made() {
        let repo = repo().await;

        let refused = register(&repo, downloaded("Zeta", "X", "X.gguf"), Some(7)).await;

        assert!(
            matches!(&refused, Err(RepositoryError::NotFound(_))),
            "{refused:?}"
        );
        assert!(repo.list().await.unwrap().is_empty());
    }

    /// A model added from disk has no repository, so a download that lands
    /// on the same file does not take its row: they stay two models.
    #[tokio::test]
    async fn a_model_added_from_disk_at_that_path_is_not_taken_over() {
        let repo = repo().await;
        let mut from_disk = make_model("From disk");
        from_disk.file_path = PathBuf::from("/models/owner_zeta-GGUF/zeta-Q8_0.gguf");
        let added = repo.insert(&from_disk).await.unwrap();

        let landed = register(&repo, downloaded("Zeta", "Q8_0", "zeta-Q8_0.gguf"), None)
            .await
            .unwrap();

        assert_ne!(landed.id, added.id);
        let kept = repo.get_by_id(added.id).await.unwrap();
        assert_eq!(kept.hf_repo_id, None);
        assert_eq!(kept.model_key, added.model_key);
        assert_eq!(repo.list().await.unwrap().len(), 2);
    }

    /// A row written again with no records keeps its key and the records it
    /// has, as a re-read of its header does.
    #[tokio::test]
    async fn a_write_with_no_records_keeps_the_key_and_the_records() {
        let repo = repo().await;
        let (model, records) = downloaded("Zeta", "X", "X.gguf");
        let first = repo.store(&model, None, Some(&records)).await.unwrap();

        let mut from_disk = make_model("Reread");
        from_disk.file_path = model.file_path.clone();
        let again = repo.store(&from_disk, Some(first.id), None).await.unwrap();

        assert_eq!(again.model_key, first.model_key);
        assert_eq!(again.hf_repo_id, first.hf_repo_id);
        let kept: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM model_files WHERE model_id = ?")
            .bind(first.id)
            .fetch_one(repo.pool())
            .await
            .unwrap();
        assert_eq!(kept, 1);
    }

    /// A row with a repository and no label, or an empty one, is refused by
    /// the schema: the label is how a Hub model is found again.
    #[tokio::test]
    async fn the_schema_refuses_a_hub_row_without_a_label() {
        let repo = repo().await;
        let id = register(&repo, downloaded("Zeta", "Q8_0", "X.gguf"), None)
            .await
            .unwrap()
            .id;

        let mut unlabelled = make_model("Unlabelled");
        unlabelled.hf_repo_id = Some("owner/zeta-GGUF".to_owned());
        let refused = repo.insert(&unlabelled).await.unwrap_err();
        let mut model = repo.get_by_id(id).await.unwrap();
        model.variant_label = Some(String::new());
        let emptied = repo.update(&model).await.unwrap_err();

        for refused in [refused, emptied] {
            assert!(
                matches!(&refused, RepositoryError::Storage(why) if why.contains("CHECK constraint failed")),
                "{refused:?}"
            );
        }
        assert_eq!(
            repo.get_by_id(id).await.unwrap().variant_label.as_deref(),
            Some("Q8_0")
        );
    }

    #[tokio::test]
    async fn insert_and_list() {
        let repo = repo().await;
        repo.insert(&make_model("Alpha")).await.unwrap();
        assert_eq!(repo.list().await.unwrap().len(), 1);
    }

    /// `insert` upserts on the model key: a second registration of the same
    /// model is not an error, it returns the same row. The paths that register
    /// a model after a download depend on this being retry-safe.
    #[tokio::test]
    async fn inserting_the_same_model_twice_upserts_rather_than_failing() {
        let repo = repo().await;

        let first = repo.insert(&make_model("Dup")).await.unwrap();
        let second = repo
            .insert(&make_model("Dup"))
            .await
            .expect("a repeat registration must not fail");

        assert_eq!(second.id, first.id, "same row, not a second one");
        assert_eq!(repo.list().await.unwrap().len(), 1);
    }

    /// The lookup `ModelService::import_from_file` asks before inserting, so
    /// that an explicit add of a file already present is a conflict instead of
    /// a silent overwrite.
    #[tokio::test]
    async fn find_by_path_locates_a_model_by_the_path_it_was_stored_under() {
        let repo = repo().await;
        let inserted = repo.insert(&make_model("Findable")).await.unwrap();

        let found = repo
            .find_by_path(&PathBuf::from("/models/Findable.gguf"))
            .await
            .unwrap()
            .expect("the model just inserted");
        assert_eq!(found.id, inserted.id);

        assert!(
            repo.find_by_path(&PathBuf::from("/models/Absent.gguf"))
                .await
                .unwrap()
                .is_none()
        );
    }

    /// The repository canonicalises on write, and callers resolve before
    /// asking, so a real file on disk round-trips. On macOS a `tempfile`
    /// directory resolves through `/private`, which is exactly the mismatch
    /// that would make a duplicate look like a new model.
    #[tokio::test]
    async fn find_by_path_matches_the_stored_canonical_path() {
        let repo = repo().await;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Real.gguf");
        std::fs::File::create(&path).unwrap();

        let inserted = repo
            .insert(&NewModel::new(
                "Real".to_string(),
                path.clone(),
                Some(7.0),
                Utc::now(),
            ))
            .await
            .unwrap();

        let resolved = gglib_core::paths::canonical(&path).expect("the file exists");
        let found = repo
            .find_by_path(&resolved)
            .await
            .unwrap()
            .expect("the resolved path must find the row stored under it");
        assert_eq!(found.id, inserted.id);
    }

    /// The key a previous build computed for an already-canonical path must
    /// not move: a library outlives the build that made it, and nothing
    /// re-keys its rows. If this value shifts, every local row in such a
    /// library becomes unreachable by its key and the next
    /// registration of that file silently appends a second row.
    ///
    /// The expectation is recomputed by hashing the `PathBuf` rather than
    /// hardcoded, because `DefaultHasher`'s output is explicitly not
    /// guaranteed stable across Rust releases. What is pinned is the
    /// relationship: hashing the canonical path must agree with hashing the
    /// `PathBuf` a previous build hashed.
    #[test]
    fn the_local_key_for_a_canonical_path_survives_the_upgrade() {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        // A real file, resolved: the point is that a genuine canonicalisation
        // runs and still lands on the previous value. A path that does not
        // exist would take the literal fallback, so no canonicalisation would
        // happen and the assertion would prove nothing about it — and would
        // break on any machine where that path did exist behind a symlink.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Qwen3-8B-Q4_K_M.gguf");
        std::fs::File::create(&file).unwrap();
        let path = gglib_core::paths::canonical(&file).expect("the file exists");
        assert_eq!(
            gglib_core::paths::canonical(&path).unwrap(),
            path,
            "the fixture must already be canonical"
        );

        // What builds up to and including c825c69d computed.
        let previous = {
            let mut hasher = DefaultHasher::new();
            path.hash(&mut hasher);
            format!("local:{:x}", hasher.finish())
        };

        let model = NewModel::new("Qwen3-8B-Q4_K_M".to_string(), path, Some(7.0), Utc::now());
        assert_eq!(
            compute_model_key(
                &model,
                &normalized_file_path_string(&model.file_path),
                None,
                None
            ),
            previous,
            "changing the local key strands every existing local row"
        );
    }

    /// One file is one model, however its path was spelled on the way in.
    ///
    /// The local `model_key` hashes the stored, resolved path. A key over the
    /// *raw* path would make two spellings of one file two rows, and one raw
    /// spelling reaching two different files one row: a registration goes into
    /// the row that holds its key, and because `name`, `param_count_b` and
    /// `architecture` stay a row's own while its `file_path` is replaced, the
    /// survivor wears the first model's identity over the second model's file.
    ///
    /// This test pins the spelling direction, the one reachable without
    /// changing the process working directory; it fails if the key hashes the
    /// path it was handed.
    ///
    /// The respelling uses `..` deliberately. `Path`'s `Eq` and `Hash` are
    /// defined over *components*, so a `.` or a doubled separator is already
    /// normalised away before any hashing happens and cannot demonstrate the
    /// difference. `..` survives as a real component — the filesystem is the
    /// only thing that can resolve it — which is exactly the gap between
    /// "the path as written" and "the file it names".
    #[tokio::test]
    async fn two_spellings_of_one_path_are_one_model() {
        let repo = repo().await;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Solo.gguf");
        std::fs::File::create(&path).unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        // Same file, a path only the filesystem can equate: `dir/sub/../Solo.gguf`.
        let respelled = dir.path().join("sub").join("..").join("Solo.gguf");
        assert_ne!(path, respelled, "the two spellings must differ literally");

        let first = repo
            .insert(&NewModel::new(
                "Solo".to_string(),
                path,
                Some(7.0),
                Utc::now(),
            ))
            .await
            .unwrap();
        let second = repo
            .insert(&NewModel::new(
                "Solo".to_string(),
                respelled,
                Some(7.0),
                Utc::now(),
            ))
            .await
            .unwrap();

        assert_eq!(
            first.id, second.id,
            "one file must be one model whichever way its path was written"
        );
        assert_eq!(repo.list().await.unwrap().len(), 1);
    }

    /// Two genuinely different files that share a basename are two models.
    ///
    /// Companion to the test above, pinning the opposite direction: this one
    /// holds under either key rule, and exists so that a future "fix" which
    /// over-normalises — hashing only the filename, say — is caught.
    #[tokio::test]
    async fn two_files_sharing_a_basename_stay_two_models() {
        let repo = repo().await;

        let root = tempfile::tempdir().unwrap();
        let alpha_path = root.path().join("projA").join("model.gguf");
        let beta_path = root.path().join("projB").join("model.gguf");
        for path in [&alpha_path, &beta_path] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(path).unwrap();
        }

        let alpha = repo
            .insert(&NewModel::new(
                "ALPHA".to_string(),
                alpha_path.clone(),
                Some(7.0),
                Utc::now(),
            ))
            .await
            .unwrap();
        let beta = repo
            .insert(&NewModel::new(
                "BETA".to_string(),
                beta_path.clone(),
                Some(7.0),
                Utc::now(),
            ))
            .await
            .unwrap();

        assert_ne!(
            alpha.id, beta.id,
            "two different files must not collapse into one row"
        );
        assert_eq!(repo.list().await.unwrap().len(), 2);

        let at_beta = repo
            .find_by_path(&gglib_core::paths::canonical(&beta_path).unwrap())
            .await
            .unwrap()
            .expect("a row at B's path");
        assert_eq!(
            at_beta.name, "BETA",
            "the row standing at B's path must be B's model, not A's identity"
        );
    }

    /// A re-registration replaces the stored header with the one it read, so
    /// `--reimport` refreshes a row a parser stored lossily; one that read no
    /// header (a download whose header was refused) keeps the stored one.
    #[tokio::test]
    async fn a_refresh_rereads_the_header_and_keeps_the_owners_keys() {
        let repo = repo().await;
        let header = |text: &str| HashMap::from([("k".to_owned(), text.to_owned())]);
        let with_note = |text: &str| {
            let mut map = header(text);
            map.insert("note".to_owned(), "mine".to_owned());
            map
        };

        let mut model = make_model("Header");
        model.metadata = with_note("[Array with 60 elements]");
        let id = repo.insert(&model).await.unwrap().id;

        model.metadata = header("[16, 4]");
        assert_eq!(
            repo.insert(&model).await.unwrap().metadata,
            with_note("[16, 4]")
        );

        model.metadata = HashMap::new();
        let kept = repo.insert(&model).await.unwrap();
        assert_eq!((kept.id, kept.metadata), (id, with_note("[16, 4]")));
    }

    /// Adding shard 2 of a model already registered is the same duplicate as
    /// adding shard 1: the row holds the first shard, and the later ones are
    /// found by its name, for a downloaded split and one added from disk.
    #[tokio::test]
    async fn find_by_path_finds_a_later_shard_as_its_model() {
        let repo = repo().await;

        let dir = tempfile::tempdir().unwrap();
        let shards = |name: &str| {
            let [first, second] =
                [1, 2].map(|i| dir.path().join(format!("{name}-0000{i}-of-00002.gguf")));
            std::fs::File::create(&first).unwrap();
            std::fs::File::create(&second).unwrap();
            (first, second)
        };
        let (downloaded_first, downloaded_second) = shards("down");
        let (local_first, local_second) = shards("local");

        let mut model = NewModel::new("Down".to_owned(), downloaded_first, Some(7.0), Utc::now());
        model.hf_repo_id = Some("owner/down-GGUF".to_owned());
        model.variant_label = Some("Q8_0".to_owned());
        let downloaded = repo.insert(&model).await.unwrap();
        let local = repo
            .insert(&NewModel::new(
                "Local".to_owned(),
                local_first,
                Some(7.0),
                Utc::now(),
            ))
            .await
            .unwrap();

        for (second, row) in [(downloaded_second, downloaded.id), (local_second, local.id)] {
            let found = repo
                .find_by_path(&gglib_core::paths::canonical(&second).unwrap())
                .await
                .unwrap()
                .expect("a later shard belongs to the model already present");
            assert_eq!(found.id, row);
        }
    }

    /// A file whose own path is a row's is that row, though its name also
    /// names another row's first shard.
    #[tokio::test]
    async fn find_by_path_prefers_the_row_at_the_exact_path() {
        let repo = repo().await;
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("m-00001-of-00002.gguf");
        let second = dir.path().join("m-00002-of-00002.gguf");
        std::fs::File::create(&first).unwrap();
        std::fs::File::create(&second).unwrap();
        repo.insert(&NewModel::new(
            "First".to_owned(),
            first,
            Some(7.0),
            Utc::now(),
        ))
        .await
        .unwrap();
        let at_second = repo
            .insert(&NewModel::new(
                "Second".to_owned(),
                second.clone(),
                Some(7.0),
                Utc::now(),
            ))
            .await
            .unwrap();

        let found = repo
            .find_by_path(&gglib_core::paths::canonical(&second).unwrap())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(found.id, at_second.id);
    }

    /// `update` writes `file_path` too, and `find_by_path` is a plain equality
    /// test against that column. A writer that stores an unresolved path makes
    /// the row unfindable — and `PATCH /api/models/{id}` reaches this with a
    /// caller-supplied path.
    #[tokio::test]
    async fn update_stores_a_canonical_path_so_the_row_stays_findable() {
        let repo = repo().await;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Updatable.gguf");
        std::fs::File::create(&path).unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();

        let inserted = repo
            .insert(&NewModel::new(
                "Updatable".to_string(),
                path.clone(),
                Some(7.0),
                Utc::now(),
            ))
            .await
            .unwrap();

        // Write the same file back under a spelling only the filesystem can
        // equate, as an API caller might.
        let mut edited = inserted.clone();
        edited.file_path = dir.path().join("sub").join("..").join("Updatable.gguf");
        repo.update(&edited).await.unwrap();

        let found = repo
            .find_by_path(&gglib_core::paths::canonical(&path).unwrap())
            .await
            .unwrap()
            .expect("an updated row must still be findable by its real path");
        assert_eq!(found.id, inserted.id);
    }

    #[tokio::test]
    async fn get_by_id_returns_inserted_model() {
        let repo = repo().await;
        let inserted = repo.insert(&make_model("Beta")).await.unwrap();
        let fetched = repo.get_by_id(inserted.id).await.unwrap();
        assert_eq!(fetched.name, "Beta");
    }

    #[tokio::test]
    async fn get_by_id_not_found_returns_error() {
        let repo = repo().await;
        let err = repo.get_by_id(999).await.unwrap_err();
        assert!(matches!(err, RepositoryError::NotFound(_)));
    }

    #[tokio::test]
    async fn get_by_name_returns_inserted_model() {
        let repo = repo().await;
        repo.insert(&make_model("Gamma")).await.unwrap();
        let fetched = repo.get_by_name("Gamma").await.unwrap();
        assert_eq!(fetched.name, "Gamma");
    }

    #[tokio::test]
    async fn get_by_name_not_found_returns_error() {
        let repo = repo().await;
        let err = repo.get_by_name("ghost").await.unwrap_err();
        assert!(matches!(err, RepositoryError::NotFound(_)));
    }

    #[tokio::test]
    async fn update_changes_model_fields() {
        let repo = repo().await;
        let mut model = repo.insert(&make_model("Delta")).await.unwrap();
        model.name = "Delta-v2".to_string();
        repo.update(&model).await.unwrap();
        assert_eq!(repo.get_by_id(model.id).await.unwrap().name, "Delta-v2");
    }

    #[tokio::test]
    async fn delete_removes_model_from_list() {
        let repo = repo().await;
        let model = repo.insert(&make_model("Epsilon")).await.unwrap();
        repo.delete(model.id).await.unwrap();
        assert!(repo.list().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn delete_not_found_returns_error() {
        let repo = repo().await;
        let err = repo.delete(999).await.unwrap_err();
        assert!(matches!(err, RepositoryError::NotFound(_)));
    }

    // ── template_caps (ADR 0007) ──────────────────────────────────────────

    fn measured_caps() -> gglib_core::domain::TemplateCaps {
        gglib_core::domain::TemplateCaps {
            supports_reasoning_effort: Some(true),
            supports_tools: Some(true),
            supports_typed_content: Some(false),
            ..Default::default()
        }
    }

    /// The row-mapper round trip: a launch's observation written by `update`
    /// is what the next read hands back, and a never-observed row reads as
    /// `None` — the tri-state's third state, straight from a NULL column.
    #[tokio::test]
    async fn update_persists_the_template_caps() {
        let repo = repo().await;
        let mut model = repo.insert(&make_model("Theta")).await.unwrap();
        assert_eq!(model.template_caps, None, "a fresh import is unobserved");

        model.template_caps = Some(measured_caps());
        repo.update(&model).await.unwrap();
        let fetched = repo.get_by_id(model.id).await.unwrap();
        assert_eq!(fetched.template_caps, Some(measured_caps()));
    }

    /// A re-import must not erase what a launch observed: `insert`'s upsert
    /// leaves the column alone, the same bargain `inference_defaults` gets.
    #[tokio::test]
    async fn upsert_preserves_recorded_template_caps() {
        let repo = repo().await;
        let inserted = repo.insert(&make_model("Kappa")).await.unwrap();

        let mut observed = inserted.clone();
        observed.template_caps = Some(measured_caps());
        repo.update(&observed).await.unwrap();

        repo.insert(&make_model("Kappa")).await.unwrap();

        let refetched = repo.get_by_id(inserted.id).await.unwrap();
        assert_eq!(refetched.template_caps, Some(measured_caps()));
    }

    /// A re-import fills a count the row lacks, and never replaces one it
    /// has: a stored count may be its owner's.
    #[tokio::test]
    async fn upsert_fills_an_unknown_count_and_keeps_a_stored_one() {
        let repo = repo().await;
        let mut unknown = make_model("Iota");
        unknown.param_count_b = None;
        let inserted = repo.insert(&unknown).await.unwrap();

        let mut counted = make_model("Iota");
        counted.param_count_b = Some(11.9);
        repo.insert(&counted).await.unwrap();
        assert_eq!(
            repo.get_by_id(inserted.id).await.unwrap().param_count_b,
            Some(11.9)
        );

        counted.param_count_b = Some(13.0);
        repo.insert(&counted).await.unwrap();
        assert_eq!(
            repo.get_by_id(inserted.id).await.unwrap().param_count_b,
            Some(11.9)
        );
    }

    #[tokio::test]
    async fn upsert_deduplicates_same_model_key() {
        let repo = repo().await;
        // Two inserts of the same path → same local model_key → UPSERT updates in place.
        repo.insert(&make_model("Zeta")).await.unwrap();
        repo.insert(&make_model("Zeta")).await.unwrap();
        assert_eq!(repo.list().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn upsert_preserves_user_curated_inference_defaults() {
        use gglib_core::domain::InferenceConfig;

        let repo = repo().await;
        let inserted = repo.insert(&make_model("Eta")).await.unwrap();

        // Simulate the user hand-tuning inference defaults after import.
        let mut curated = inserted.clone();
        curated.inference_defaults = Some(InferenceConfig {
            temperature: Some(0.42),
            ..Default::default()
        });
        repo.update(&curated).await.unwrap();

        // Re-registering the same model (same model_key) must not clobber
        // the curated defaults with the freshly-built NewModel's None.
        repo.insert(&make_model("Eta")).await.unwrap();

        let refetched = repo.get_by_id(inserted.id).await.unwrap();
        assert_eq!(
            refetched.inference_defaults.and_then(|c| c.temperature),
            Some(0.42)
        );
    }

    /// `defaults_origin` must survive a re-import exactly like
    /// `inference_defaults` does — it describes that field, so it has to
    /// move with it, not get silently reset to whatever the fresh import
    /// would have written.
    #[tokio::test]
    async fn upsert_preserves_defaults_origin_alongside_curated_defaults() {
        use gglib_core::domain::{DefaultsOrigin, InferenceConfig};

        let repo = repo().await;
        let inserted = repo.insert(&make_model("Theta2")).await.unwrap();

        let mut curated = inserted.clone();
        curated.inference_defaults = Some(InferenceConfig {
            temperature: Some(0.42),
            ..Default::default()
        });
        curated.defaults_origin = Some(DefaultsOrigin::User);
        repo.update(&curated).await.unwrap();

        // Re-registering the same model must not reset the origin either.
        repo.insert(&make_model("Theta2")).await.unwrap();

        let refetched = repo.get_by_id(inserted.id).await.unwrap();
        assert_eq!(refetched.defaults_origin, Some(DefaultsOrigin::User));
    }

    #[tokio::test]
    async fn get_by_name_is_deterministic_for_duplicate_names() {
        let repo = repo().await;
        // Two distinct model_keys (different file paths) sharing one name.
        let first = repo.insert(&make_model("Theta")).await.unwrap();
        let mut second_source = make_model("Theta");
        second_source.file_path = PathBuf::from("/models/Theta-2.gguf");
        repo.insert(&second_source).await.unwrap();

        // Deterministic: always resolves to the lowest id, not storage order.
        let resolved = repo.get_by_name("Theta").await.unwrap();
        assert_eq!(resolved.id, first.id);
    }
}

#[cfg(test)]
#[path = "sqlite_model_repository_projector_tests.rs"]
mod projector_tests;

#[cfg(test)]
#[path = "sqlite_model_repository_components_tests.rs"]
mod components_tests;

#[cfg(test)]
#[path = "sqlite_model_repository_listed_id_tests.rs"]
mod listed_id_tests;

#[cfg(test)]
#[path = "sqlite_model_repository_component_files_tests.rs"]
mod component_files_tests;

#[cfg(test)]
#[path = "sqlite_model_repository_header_facts_tests.rs"]
mod header_facts_tests;

#[cfg(test)]
#[path = "sqlite_model_repository_unreadable_tests.rs"]
mod unreadable_tests;

#[cfg(test)]
#[path = "sqlite_model_repository_tool_flag_tests.rs"]
mod tool_flag_tests;
