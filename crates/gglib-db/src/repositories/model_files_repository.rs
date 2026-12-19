//! Repository for the records of each model's files.
//!
//! Each record holds a file's role, and the size and SHA-256 the Hub listed
//! for it, which verification and the update check compare against.

use gglib_core::domain::{ModelFile, NewModelFile, SameFile};
use gglib_core::ports::{ModelFilesRepositoryPort, RepositoryError};
use sqlx::SqlitePool;

use super::row_mappers::map_model_file_row;

/// Repository for model file database operations.
#[derive(Clone)]
pub struct ModelFilesRepository {
    pool: SqlitePool,
}

/// A failure of the database, in its own words.
fn storage(e: &sqlx::Error) -> RepositoryError {
    RepositoryError::Storage(e.to_string())
}

/// A size as a column holds it.
fn stored_size(size: u64) -> i64 {
    i64::try_from(size).unwrap_or(i64::MAX)
}

#[async_trait::async_trait]
impl ModelFilesRepositoryPort for ModelFilesRepository {
    /// One transaction: the model's records are replaced by `files`, and
    /// each other model's record of the same file takes its size and
    /// SHA-256.
    async fn record(
        &self,
        model_id: i64,
        files: &[NewModelFile],
        same_file_elsewhere: &[SameFile],
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await.map_err(|e| storage(&e))?;
        sqlx::query("DELETE FROM model_files WHERE model_id = ?")
            .bind(model_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| storage(&e))?;
        for file in files {
            sqlx::query(
                r"
                INSERT INTO model_files (model_id, file_index, file_path, role, size, sha256)
                VALUES (?, ?, ?, ?, ?, ?)
                ",
            )
            .bind(model_id)
            .bind(file.file_index)
            .bind(&file.file_path)
            .bind(file.role.as_str())
            .bind(stored_size(file.size))
            .bind(&file.sha256)
            .execute(&mut *tx)
            .await
            .map_err(|e| storage(&e))?;
        }
        for same in same_file_elsewhere {
            sqlx::query(
                r"
                UPDATE model_files SET size = ?, sha256 = ?
                WHERE model_id = ? AND file_path = ?
                ",
            )
            .bind(stored_size(same.size))
            .bind(&same.sha256)
            .bind(same.model_id)
            .bind(&same.file_path)
            .execute(&mut *tx)
            .await
            .map_err(|e| storage(&e))?;
        }
        tx.commit().await.map_err(|e| storage(&e))
    }

    /// Returns files ordered by `file_index`.
    async fn get_by_model_id(&self, model_id: i64) -> Result<Vec<ModelFile>, RepositoryError> {
        let rows = sqlx::query(
            r"
            SELECT model_id, file_index, file_path, role, size, sha256
            FROM model_files
            WHERE model_id = ?
            ORDER BY file_index ASC
            ",
        )
        .bind(model_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| storage(&e))?;

        rows.iter()
            .map(|row| map_model_file_row(row).map_err(|e| storage(&e)))
            .collect()
    }
}

impl ModelFilesRepository {
    /// Create a new `ModelFilesRepository`.
    pub const fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::setup_test_database;
    use chrono::Utc;
    use gglib_core::domain::{ComponentRole, ModelFileRole, NewModel};
    use std::path::PathBuf;

    async fn setup_test_model(pool: &SqlitePool, path: &str) -> i64 {
        use crate::repositories::SqliteModelRepository;
        use gglib_core::ModelRepository;

        let model_repo = SqliteModelRepository::new(pool.clone());
        let new_model = NewModel::new(
            "Test Model".to_string(),
            PathBuf::from(path),
            Some(7.0),
            Utc::now(),
        );
        model_repo.insert(&new_model).await.unwrap().id
    }

    fn file(
        model_id: i64,
        index: i32,
        path: &str,
        role: ModelFileRole,
        digit: char,
    ) -> NewModelFile {
        NewModelFile {
            model_id,
            file_index: index,
            file_path: path.to_owned(),
            role,
            size: 1024 * u64::try_from(index + 1).unwrap(),
            sha256: digit.to_string().repeat(64),
        }
    }

    /// A model's files are recorded with their roles, sizes and SHA-256s,
    /// and read back in file order.
    #[tokio::test]
    async fn a_models_files_are_recorded_and_read_back_in_order() {
        let pool = setup_test_database().await.unwrap();
        let model_id = setup_test_model(&pool, "/tmp/test.gguf").await;
        let repo = ModelFilesRepository::new(pool);
        let files = [
            file(model_id, 0, "model.gguf", ModelFileRole::Weights, 'a'),
            file(model_id, 1, "mmproj.gguf", ModelFileRole::Projector, 'b'),
            file(
                model_id,
                2,
                "/models/o_vae/ae.safetensors",
                ModelFileRole::Component(ComponentRole::Vae),
                'c',
            ),
        ];

        repo.record(model_id, &files, &[]).await.unwrap();

        assert_eq!(repo.get_by_model_id(model_id).await.unwrap(), files);
    }

    /// Recording a model's files again replaces the records it had: one
    /// it no longer has goes, and the rest take what was just recorded.
    #[tokio::test]
    async fn recording_again_replaces_the_models_records() {
        let pool = setup_test_database().await.unwrap();
        let model_id = setup_test_model(&pool, "/tmp/test.gguf").await;
        let repo = ModelFilesRepository::new(pool);
        let old = [
            file(model_id, 0, "model.gguf", ModelFileRole::Weights, 'a'),
            file(
                model_id,
                1,
                "mmproj-old.gguf",
                ModelFileRole::Projector,
                'b',
            ),
        ];
        repo.record(model_id, &old, &[]).await.unwrap();

        let new = [file(model_id, 0, "model.gguf", ModelFileRole::Weights, 'd')];
        repo.record(model_id, &new, &[]).await.unwrap();

        assert_eq!(repo.get_by_model_id(model_id).await.unwrap(), new);
    }

    /// Another model's record of the same file takes the size and SHA-256
    /// just recorded, and nothing else of it changes.
    #[tokio::test]
    async fn another_models_record_of_the_same_file_takes_its_size_and_sha256() {
        let pool = setup_test_database().await.unwrap();
        let first = setup_test_model(&pool, "/tmp/first.gguf").await;
        let second = setup_test_model(&pool, "/tmp/second.gguf").await;
        let repo = ModelFilesRepository::new(pool);
        let shared = "/models/o_vae/ae.safetensors";
        let vae = ModelFileRole::Component(ComponentRole::Vae);
        repo.record(second, &[file(second, 1, shared, vae, 'a')], &[])
            .await
            .unwrap();

        let same = SameFile {
            model_id: second,
            file_path: shared.to_owned(),
            size: 4096,
            sha256: "e".repeat(64),
        };
        repo.record(first, &[file(first, 1, shared, vae, 'e')], &[same])
            .await
            .unwrap();

        let theirs = repo.get_by_model_id(second).await.unwrap();
        assert_eq!(theirs.len(), 1);
        assert_eq!(
            (theirs[0].size, theirs[0].sha256.as_str()),
            (4096, "e".repeat(64).as_str())
        );
        assert_eq!((theirs[0].file_index, theirs[0].role), (1, vae));
    }

    /// A record whose SHA-256 is not 64 characters is refused, and with it
    /// every write of the same call: the model keeps the records it had.
    #[tokio::test]
    async fn a_record_that_fails_writes_nothing() {
        let pool = setup_test_database().await.unwrap();
        let model_id = setup_test_model(&pool, "/tmp/test.gguf").await;
        let repo = ModelFilesRepository::new(pool);
        let kept = [file(model_id, 0, "model.gguf", ModelFileRole::Weights, 'a')];
        repo.record(model_id, &kept, &[]).await.unwrap();

        let mut short = file(model_id, 0, "model.gguf", ModelFileRole::Weights, 'b');
        short.sha256 = "b".repeat(40);
        let refused = repo.record(model_id, &[short], &[]).await;

        assert!(
            matches!(refused, Err(RepositoryError::Storage(_))),
            "{refused:?}"
        );
        assert_eq!(repo.get_by_model_id(model_id).await.unwrap(), kept);
    }

    /// What the database says of a failure is the whole of the error: a
    /// caller that reports it adds only the `Storage` label.
    #[tokio::test]
    async fn a_failure_of_the_database_is_a_storage_error_in_its_words() {
        let pool = setup_test_database().await.unwrap();
        let model_id = setup_test_model(&pool, "/tmp/test.gguf").await;
        sqlx::query("DROP TABLE model_files")
            .execute(&pool)
            .await
            .unwrap();
        let repo = ModelFilesRepository::new(pool);
        let one = file(model_id, 0, "m.gguf", ModelFileRole::Weights, 'a');

        let failures = [
            repo.record(model_id, &[one], &[]).await.unwrap_err(),
            repo.get_by_model_id(model_id).await.unwrap_err(),
        ];

        let said = "error returned from database: (code: 1) no such table: model_files";
        for failure in failures {
            assert!(
                matches!(&failure, RepositoryError::Storage(why) if why == said),
                "{failure:?}"
            );
        }
    }
}
