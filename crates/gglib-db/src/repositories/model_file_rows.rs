//! The rows of `model_files`, written beside a model's own row by
//! `SqliteModelRepository`. `ModelFilesRepository` reads them.

use gglib_core::RepositoryError;
use gglib_core::domain::{ModelFileRole, ModelRecords, NewModelFile};
use sqlx::SqliteConnection;

fn storage(error: &sqlx::Error) -> RepositoryError {
    RepositoryError::Storage(error.to_string())
}

/// A size as a column holds it.
fn stored_size(size: u64) -> i64 {
    i64::try_from(size).unwrap_or(i64::MAX)
}

/// Replace model `model_id`'s records with `records`' own files, and give
/// each other model's record of the same file its size and SHA-256, on
/// `conn`, which holds the transaction the model's row and links are written
/// in.
pub(super) async fn replace(
    conn: &mut SqliteConnection,
    model_id: i64,
    records: &ModelRecords,
) -> Result<(), RepositoryError> {
    sqlx::query("DELETE FROM model_files WHERE model_id = ?")
        .bind(model_id)
        .execute(&mut *conn)
        .await
        .map_err(|e| storage(&e))?;
    for file in &records.files {
        insert(conn, model_id, file).await?;
    }
    for same in &records.same_file_elsewhere {
        sqlx::query(
            "UPDATE model_files SET size = ?, sha256 = ? WHERE model_id = ? AND file_path = ?",
        )
        .bind(stored_size(same.size))
        .bind(&same.sha256)
        .bind(same.model_id)
        .bind(&same.file_path)
        .execute(&mut *conn)
        .await
        .map_err(|e| storage(&e))?;
    }
    Ok(())
}

/// Write `file` as model `model_id`'s record. A component's is written only
/// when the model links that very file in its role: a companion the model
/// does not draw with is not one of its files.
async fn insert(
    conn: &mut SqliteConnection,
    model_id: i64,
    file: &NewModelFile,
) -> Result<(), RepositoryError> {
    if let ModelFileRole::Component(role) = file.role {
        let linked: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM model_components WHERE model_id = ? AND role = ? AND path = ?",
        )
        .bind(model_id)
        .bind(role.as_str())
        .bind(&file.file_path)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| storage(&e))?;
        if linked.is_none() {
            return Ok(());
        }
    }
    sqlx::query(
        "INSERT INTO model_files (model_id, file_index, file_path, role, size, sha256) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(model_id)
    .bind(file.file_index)
    .bind(&file.file_path)
    .bind(file.role.as_str())
    .bind(stored_size(file.size))
    .bind(&file.sha256)
    .execute(&mut *conn)
    .await
    .map_err(|e| storage(&e))?;
    Ok(())
}

#[cfg(test)]
#[path = "model_file_rows_tests.rs"]
mod tests;
