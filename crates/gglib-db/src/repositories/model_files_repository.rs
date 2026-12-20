//! Repository for the records of each model's files.
//!
//! Each record holds a file's role, and the size and SHA-256 the Hub listed
//! for it, which verification and the update check compare against. They are
//! written with the model's row, by `SqliteModelRepository`.

use gglib_core::domain::ModelFile;
use gglib_core::ports::{ModelFilesRepositoryPort, RepositoryError};
use sqlx::SqlitePool;

use super::row_mappers::map_model_file_row;

/// Reads the records of each model's files.
#[derive(Clone)]
pub struct ModelFilesRepository {
    pool: SqlitePool,
}

/// A failure of the database, in its own words.
fn storage(e: &sqlx::Error) -> RepositoryError {
    RepositoryError::Storage(e.to_string())
}

#[async_trait::async_trait]
impl ModelFilesRepositoryPort for ModelFilesRepository {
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

    /// What the database says of a failure is the whole of the error: a
    /// caller that reports it adds only the `Storage` label.
    #[tokio::test]
    async fn a_failure_of_the_database_is_a_storage_error_in_its_words() {
        let pool = setup_test_database().await.unwrap();
        sqlx::query("DROP TABLE model_files")
            .execute(&pool)
            .await
            .unwrap();

        let failure = ModelFilesRepository::new(pool)
            .get_by_model_id(1)
            .await
            .unwrap_err();

        let said = "error returned from database: (code: 1) no such table: model_files";
        assert!(
            matches!(&failure, RepositoryError::Storage(why) if why == said),
            "{failure:?}"
        );
    }
}
