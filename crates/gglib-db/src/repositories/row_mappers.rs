//! Row mapping helpers for `SQLite` queries.

use chrono::{DateTime, NaiveDateTime, Utc};
use gglib_core::domain::benchmark::ModelBenchmarkSummary;
use gglib_core::domain::{DefaultsOrigin, InferenceConfig};
use gglib_core::{Model, ModelCapabilities, RepositoryError};
use sqlx::Row;
use std::path::Path;

/// Shared SELECT column list for model queries (no table alias required).
pub(crate) const MODEL_SELECT_COLUMNS: &str = "id, name, file_path, projector_path, param_count_b, architecture, variant_label, file_type, bits_per_weight, context_length, expert_count, expert_used_count, expert_shared_count, metadata, added_at, hf_repo_id, tags, capabilities, inference_defaults, defaults_origin, server_defaults, model_key, template_caps, image_family";

/// Additional columns to SELECT when the model query includes a LEFT JOIN
/// with `model_benchmark_summaries s`. All columns are aliased with an `s_`
/// prefix to avoid conflicts and allow defensive parsing in `row_to_model`.
pub(crate) const BENCHMARK_SUMMARY_COLUMNS: &str = "s.model_id AS s_model_id, \
     s.best_tg_tps AS s_best_tg_tps, \
     s.best_pp_tps AS s_best_pp_tps, \
     s.latest_tg_tps AS s_latest_tg_tps, \
     s.latest_pp_tps AS s_latest_pp_tps, \
     s.latest_backend AS s_latest_backend, \
     s.perf_run_count AS s_perf_run_count, \
     s.compare_run_count AS s_compare_run_count, \
     s.last_benchmarked_at AS s_last_benchmarked_at, \
     s.updated_at AS s_updated_at";

/// Helper to parse datetime strings that may have "UTC" suffix.
pub(crate) fn parse_datetime(datetime_str: Option<String>) -> Option<DateTime<Utc>> {
    datetime_str.and_then(|s| {
        let trimmed = s.trim_end_matches(" UTC");
        NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S%.f")
            .map(|dt| DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc))
            .ok()
    })
}

/// A context length as the `context_length` column holds it.
#[expect(
    clippy::cast_possible_wrap,
    reason = "the column holds the u64's bits; `context_length_from_column` casts them back, so every value round-trips"
)]
pub(crate) const fn context_length_column(length: u64) -> i64 {
    length as i64
}

/// The context length a `context_length` column holds.
#[expect(
    clippy::cast_sign_loss,
    reason = "the inverse of `context_length_column`: a negative value is a u64 above i64::MAX, stored as its bits"
)]
const fn context_length_from_column(column: i64) -> u64 {
    column as u64
}

/// The error a column of model `id` that does not decode is: a storage
/// error that names the model and the column.
fn undecodable(id: i64, column: &str, why: impl std::fmt::Display) -> RepositoryError {
    RepositoryError::Storage(format!(
        "model {id}'s {column} column does not decode: {why}"
    ))
}

/// Parse a database row into a Model.
///
/// The columns whose form never varies (the dates, the numbers, the tags
/// and the metadata) are read strictly: a value that does not decode is
/// [`undecodable`]'s error. The ones a newer build of the same generation
/// may write values into that this build does not know (`image_family`,
/// `defaults_origin`, `inference_defaults`, `server_defaults`,
/// `template_caps`, `capabilities`) are read leniently, each as it says.
#[expect(
    clippy::too_many_lines,
    reason = "one field read per column of the model row, in column order; splitting it would split the row"
)]
pub(crate) fn row_to_model(row: &sqlx::sqlite::SqliteRow) -> Result<Model, RepositoryError> {
    let id: i64 = row
        .try_get("id")
        .map_err(|e| RepositoryError::Storage(e.to_string()))?;

    let context_length: Option<u64> = row
        .try_get::<Option<i64>, _>("context_length")
        .map_err(|e| RepositoryError::Storage(e.to_string()))?
        .map(context_length_from_column);

    let metadata_json: String = row
        .try_get("metadata")
        .map_err(|e| RepositoryError::Storage(e.to_string()))?;
    let metadata =
        serde_json::from_str(&metadata_json).map_err(|e| undecodable(id, "metadata", e))?;

    let tags_json: String = row
        .try_get("tags")
        .map_err(|e| RepositoryError::Storage(e.to_string()))?;
    let tags = serde_json::from_str(&tags_json).map_err(|e| undecodable(id, "tags", e))?;

    let added_at_str: Option<String> = row
        .try_get("added_at")
        .map_err(|e| RepositoryError::Storage(e.to_string()))?;
    let added_at = parse_datetime(added_at_str.clone())
        .ok_or_else(|| undecodable(id, "added_at", format!("{added_at_str:?} is no time")))?;

    let expert = |column: &str| {
        row.try_get::<Option<u32>, _>(column)
            .map_err(|e| undecodable(id, column, e))
    };

    // Lenient: a newer build of this generation may write defaults, or an
    // origin, this build cannot read; they read as none, and as a person's.
    let inference_defaults: Option<InferenceConfig> = row
        .try_get::<Option<String>, _>("inference_defaults")
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str(&json).ok());
    let defaults_origin = resolve_defaults_origin(
        row.try_get::<Option<String>, _>("defaults_origin")
            .ok()
            .flatten(),
        inference_defaults.as_ref(),
    );

    Ok(Model {
        id,
        name: row
            .try_get("name")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?,
        model_key: row
            .try_get("model_key")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?,
        file_path: row
            .try_get::<String, _>("file_path")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?
            .into(),
        projector_path: row
            .try_get::<Option<String>, _>("projector_path")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?
            .map(Into::into),
        param_count_b: row
            .try_get("param_count_b")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?,
        architecture: row
            .try_get("architecture")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?,
        variant_label: row
            .try_get("variant_label")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?,
        // A number outside `u32` is no type llama.cpp writes.
        file_type: row
            .try_get::<Option<i64>, _>("file_type")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?
            .map(|number| u32::try_from(number).map_err(|e| undecodable(id, "file_type", e)))
            .transpose()?
            .map(gglib_core::domain::FileType),
        bits_per_weight: row
            .try_get("bits_per_weight")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?,
        context_length,
        expert_count: expert("expert_count")?,
        expert_used_count: expert("expert_used_count")?,
        expert_shared_count: expert("expert_shared_count")?,
        metadata,
        added_at,
        hf_repo_id: row
            .try_get("hf_repo_id")
            .map_err(|e| RepositoryError::Storage(e.to_string()))?,
        tags,
        // Lenient: bits a newer build knows and this one does not are
        // dropped.
        capabilities: row
            .try_get::<u32, _>("capabilities")
            .ok()
            .map(ModelCapabilities::from_bits_truncate)
            .unwrap_or_default(),
        inference_defaults,
        defaults_origin,
        // Lenient, as the inference defaults are.
        server_defaults: row
            .try_get::<Option<String>, _>("server_defaults")
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok()),
        // Lenient: a NULL column is "never observed" (ADR 0007's third
        // state), and JSON a newer build wrote that this one cannot read
        // degrades to the same answer rather than failing the whole row.
        template_caps: row
            .try_get::<Option<String>, _>("template_caps")
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok()),
        // Defensively attempt to read benchmark summary columns (only present
        // when the query includes a LEFT JOIN with model_benchmark_summaries).
        benchmark_summary: try_read_summary(row),
        // Lenient: a family a newer build knows and this one does not reads
        // as no family.
        image_family: row
            .try_get::<Option<String>, _>("image_family")
            .ok()
            .flatten()
            .and_then(|name| name.parse().ok()),
        // Rows of their own table; the repository reads them beside this one.
        components: Vec::new(),
    })
}

/// Resolve a model's `defaults_origin`.
///
/// `stored` is whatever is actually in the `defaults_origin` column,
/// unparsed. When it names a known origin, that's the answer. Otherwise the
/// defaults are a person's, as `ModelSamplingContext::model_rungs` ranks
/// defaults with no origin: gglib labels everything it writes itself, but a
/// `Model` may carry defaults with no origin, and the repository stores what
/// it carries.
///
/// Always `None` when there is no `inference_defaults` to have an origin at
/// all, regardless of what the column says — a stale/orphaned value there
/// would be meaningless.
fn resolve_defaults_origin(
    stored: Option<String>,
    inference_defaults: Option<&InferenceConfig>,
) -> Option<DefaultsOrigin> {
    inference_defaults?;
    Some(
        stored
            .and_then(|s| s.parse::<DefaultsOrigin>().ok())
            .unwrap_or(DefaultsOrigin::User),
    )
}

/// Try to read benchmark summary columns from a row.
///
/// Returns `None` if the `s_model_id` column is absent (query has no JOIN) or
/// if the joined row was NULL (model has no benchmark data yet).
fn try_read_summary(row: &sqlx::sqlite::SqliteRow) -> Option<ModelBenchmarkSummary> {
    // s_model_id is the sentinel: absent means no JOIN was present;
    // NULL means LEFT JOIN found no matching summary row.
    let model_id: i64 = row.try_get("s_model_id").ok().flatten()?;

    let last_benchmarked_at_str: Option<String> =
        row.try_get("s_last_benchmarked_at").ok().flatten();
    let updated_at_str: Option<String> = row.try_get("s_updated_at").ok().flatten();

    Some(ModelBenchmarkSummary {
        model_id,
        best_tg_tps: row.try_get("s_best_tg_tps").ok().flatten(),
        best_pp_tps: row.try_get("s_best_pp_tps").ok().flatten(),
        latest_tg_tps: row.try_get("s_latest_tg_tps").ok().flatten(),
        latest_pp_tps: row.try_get("s_latest_pp_tps").ok().flatten(),
        latest_backend: row.try_get("s_latest_backend").ok().flatten(),
        perf_run_count: row.try_get("s_perf_run_count").ok().flatten().unwrap_or(0),
        compare_run_count: row
            .try_get("s_compare_run_count")
            .ok()
            .flatten()
            .unwrap_or(0),
        last_benchmarked_at: parse_datetime(last_benchmarked_at_str).unwrap_or_else(Utc::now),
        updated_at: parse_datetime(updated_at_str).unwrap_or_else(Utc::now),
    })
}

/// Normalizes a file path to a canonical string representation.
///
/// Delegates so that the stored column, the `model_key` derived from it and
/// the duplicate lookup that reads it all share one definition of "the same
/// file"; see [`gglib_core::paths::canonical_model_path`].
pub(crate) fn normalized_file_path_string(path: &Path) -> String {
    gglib_core::paths::canonical_model_path_string(path)
}

/// Parse a database row into a `ModelFile`. A role no record is written
/// with is a decode error.
pub(crate) fn map_model_file_row(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<gglib_core::domain::ModelFile, sqlx::Error> {
    let role: String = row.try_get("role")?;
    let size: i64 = row.try_get("size")?;
    Ok(gglib_core::domain::ModelFile {
        model_id: row.try_get("model_id")?,
        file_index: row.try_get("file_index")?,
        file_path: row.try_get("file_path")?,
        role: role
            .parse()
            .map_err(|e: String| sqlx::Error::ColumnDecode {
                index: "role".to_owned(),
                source: e.into(),
            })?,
        size: u64::try_from(size).unwrap_or(0),
        sha256: row.try_get("sha256")?,
    })
}

#[cfg(test)]
#[path = "row_mappers_tests.rs"]
mod defaults_origin_tests;
