//! Model verification service for integrity checking and update detection.
//!
//! This service provides:
//! - Integrity verification via SHA-256 hash comparison against the SHA-256
//!   each file's record holds, as the Hub listed it
//! - Update detection, in `model_verification_remote`
//! - One verification of a model at a time

use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::model_verification_health::damaged_line;
use crate::domain::{ModelFile, ModelFileRole, ModelFolder};
use crate::ports::{HfClientPort, ModelFilesRepositoryPort, ModelRepository, RepositoryError};

// ============================================================================
// Domain Types
// ============================================================================

/// Progress status for an individual shard verification.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ShardProgress {
    /// Verification starting for this shard.
    Starting,
    /// Currently hashing the file.
    Hashing {
        /// Percentage complete (0-100).
        percent: u8,
        /// Bytes processed so far.
        bytes_processed: u64,
        /// Total bytes in the file.
        total_bytes: u64,
    },
    /// Verification completed for this shard.
    Completed {
        /// Health status of this shard.
        health: ShardHealth,
    },
}

/// Health status of an individual shard after verification.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub enum ShardHealth {
    /// The file hashes to the SHA-256 its record holds.
    Healthy,
    /// The file hashes to another SHA-256 than its record holds.
    Corrupt {
        /// The SHA-256 its record holds, as the Hub listed it.
        expected: String,
        /// Actual computed SHA256 hash.
        actual: String,
    },
    /// File is missing from disk.
    Missing,
}

/// What one of a model's files is, as verification names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub enum VerifiedFileKind {
    /// Weights shard `number` of `of`, counted from 1 over the weights alone.
    Shard {
        /// This shard's number, from 1.
        number: usize,
        /// How many weights files the model has.
        of: usize,
    },
    /// The projector downloaded with the weights.
    Projector,
    /// An image model's companion, recorded by its absolute path.
    Companion,
}

impl VerifiedFileKind {
    /// The kind of each of `files`, a model's rows in file order, by the
    /// role each records: a companion, the projector, or a weights shard.
    #[must_use]
    pub fn of_rows(files: &[ModelFile]) -> Vec<Self> {
        let kind_of = |file: &ModelFile| match file.role {
            ModelFileRole::Component(_) => Some(Self::Companion),
            ModelFileRole::Projector => Some(Self::Projector),
            ModelFileRole::Weights => None,
        };
        let rows = || files.iter();
        let of = rows().filter(|&row| kind_of(row).is_none()).count();
        let mut number = 0;
        rows()
            .map(|row| {
                kind_of(row).unwrap_or_else(|| {
                    number += 1;
                    Self::Shard { number, of }
                })
            })
            .collect()
    }

    /// How a line of verify's output names the file: `Shard 1/2`,
    /// `Projector`, `Companion`.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Shard { number, of } => format!("Shard {number}/{of}"),
            Self::Projector => "Projector".to_owned(),
            Self::Companion => "Companion".to_owned(),
        }
    }
}

/// Progress update during model verification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationProgress {
    /// Model ID being verified.
    pub model_id: i64,
    /// The index of the file being verified among the model's files.
    pub shard_index: usize,
    /// How many files the model has.
    pub total_shards: usize,
    /// What the file being verified is.
    pub kind: VerifiedFileKind,
    /// Progress status for this shard.
    pub shard_progress: ShardProgress,
}

/// Complete verification report for a model.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub struct VerificationReport {
    /// Model ID that was verified.
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    pub model_id: i64,
    /// Overall health status.
    pub overall_health: OverallHealth,
    /// Health status for each shard.
    pub shards: Vec<ShardHealthReport>,
    /// How many files are corrupt or missing, as a person reads it
    /// ([`damaged_line`](super::damaged_line)): `2 files damaged`. `None`
    /// when none is.
    pub damage: Option<String>,
    /// When the verification was performed.
    pub verified_at: chrono::DateTime<Utc>,
}

/// A model's verdict after a file check, as [`OverallHealth::of`] gives
/// it from each file's health.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum OverallHealth {
    /// Every file matched the SHA-256 its record holds.
    Healthy,
    /// One or more files are corrupt or missing.
    Unhealthy,
}

/// Health report for a single file of a model.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub struct ShardHealthReport {
    /// The file's index among the model's files.
    pub index: usize,
    /// What the file is.
    pub kind: VerifiedFileKind,
    /// File path.
    pub file_path: String,
    /// Health status.
    pub health: ShardHealth,
}

/// Where a file being verified stands among its model's files.
#[derive(Debug, Clone, Copy)]
struct FilePlace {
    /// Its index among the model's files.
    index: usize,
    /// How many files the model has.
    total: usize,
    /// What it is.
    kind: VerifiedFileKind,
}

impl FilePlace {
    /// The progress of model `model_id`'s verification at this file.
    const fn progress(self, model_id: i64, shard_progress: ShardProgress) -> VerificationProgress {
        VerificationProgress {
            model_id,
            shard_index: self.index,
            total_shards: self.total,
            kind: self.kind,
            shard_progress,
        }
    }
}

// ============================================================================
// One at a time
// ============================================================================

/// The models being verified.
#[derive(Clone, Default)]
pub(super) struct Verifying(Arc<Mutex<HashSet<i64>>>);

/// A model's verification under way: it is over when this is dropped.
pub(super) struct VerifyingModel {
    model_id: i64,
    all: Verifying,
}

impl Verifying {
    /// Begin verifying model `model_id`.
    ///
    /// # Errors
    ///
    /// A message when it is being verified already.
    fn begin(&self, model_id: i64) -> Result<VerifyingModel, String> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !all.insert(model_id) {
            return Err(format!("Model {model_id} is already being verified"));
        }
        drop(all);
        Ok(VerifyingModel {
            model_id,
            all: self.clone(),
        })
    }
}

impl Drop for VerifyingModel {
    fn drop(&mut self) {
        let mut all = self.all.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&self.model_id);
    }
}

// ============================================================================
// Service
// ============================================================================

/// Model verification service.
pub struct ModelVerificationService {
    /// Repository for model metadata.
    pub(super) model_repo: Arc<dyn ModelRepository>,
    /// Repository for model file metadata.
    pub(super) model_files_repo: Arc<dyn ModelFilesRepositoryPort>,
    /// `HuggingFace` client for update checks.
    pub(super) hf_client: Arc<dyn HfClientPort>,
    /// The models being verified now.
    verifying: Verifying,
}

impl ModelVerificationService {
    /// Create a new verification service.
    pub fn new(
        model_repo: Arc<dyn ModelRepository>,
        model_files_repo: Arc<dyn ModelFilesRepositoryPort>,
        hf_client: Arc<dyn HfClientPort>,
    ) -> Self {
        Self {
            model_repo,
            model_files_repo,
            hf_client,
            verifying: Verifying::default(),
        }
    }

    /// Verify the integrity of a model by computing SHA256 hashes.
    ///
    /// Returns a channel for progress updates and a handle to the verification task.
    ///
    /// # Arguments
    ///
    /// * `model_id` - ID of the model to verify
    ///
    /// # Returns
    ///
    /// * `receiver` - Channel for receiving progress updates
    /// * `handle` - Join handle for the verification task
    pub async fn verify_model_integrity(
        &self,
        model_id: i64,
    ) -> Result<
        (
            mpsc::Receiver<VerificationProgress>,
            JoinHandle<Result<VerificationReport, RepositoryError>>,
        ),
        String,
    > {
        let verifying = self.verifying.begin(model_id)?;

        // Get model and file metadata
        let model = self
            .model_repo
            .get_by_id(model_id)
            .await
            .map_err(|e| format!("Failed to get model: {e}"))?;

        let model_files = self.files_to_verify(model_id).await?;

        if model_files.is_empty() {
            return Err("No model files found for verification".to_string());
        }

        // The folder the download wrote the files in, where each row is read.
        let folder = ModelFolder::of(&model.file_path, &model_files);
        let kinds = VerifiedFileKind::of_rows(&model_files);

        let total_shards = model_files.len();

        // Create progress channel
        let (tx, rx) = mpsc::channel(100);

        // Clone dependencies for the async task
        let _model_repo = Arc::clone(&self.model_repo);

        // Spawn verification task
        let handle = tokio::spawn(async move {
            // Held until the files are read.
            let _verifying = verifying;
            let mut shard_reports = Vec::new();

            for (index, (file, kind)) in model_files.iter().zip(kinds).enumerate() {
                let place = FilePlace {
                    index,
                    total: total_shards,
                    kind,
                };
                // Send starting progress
                let _ = tx
                    .send(place.progress(model_id, ShardProgress::Starting))
                    .await;

                let resolved_path = folder.file(&file.file_path);
                let health = Self::verify_shard(file, &resolved_path, model_id, place, &tx).await;

                shard_reports.push(ShardHealthReport {
                    index,
                    kind,
                    file_path: file.file_path.clone(),
                    health: health.clone(),
                });

                // Send completion progress
                let _ = tx
                    .send(place.progress(model_id, ShardProgress::Completed { health }))
                    .await;
            }

            Ok(VerificationReport {
                model_id,
                overall_health: OverallHealth::of(shard_reports.iter().map(|s| &s.health)),
                damage: damaged_line(
                    shard_reports
                        .iter()
                        .filter(|shard| shard.health.is_damaged())
                        .count(),
                ),
                shards: shard_reports,
                verified_at: Utc::now(),
            })
        });

        Ok((rx, handle))
    }

    /// Verify a single shard by computing its SHA-256 and comparing it with
    /// the one its record holds.
    #[allow(clippy::cognitive_complexity)]
    async fn verify_shard(
        file: &ModelFile,
        resolved_path: &Path,
        model_id: i64,
        place: FilePlace,
        tx: &mpsc::Sender<VerificationProgress>,
    ) -> ShardHealth {
        let expected_oid = &file.sha256;

        let file_path = resolved_path;

        // Check if file exists
        if !file_path.exists() {
            return ShardHealth::Missing;
        }

        // Compute SHA256 in a blocking task
        let path_owned = file_path.to_path_buf();
        let tx_clone = tx.clone();

        let result = tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
            let mut file = File::open(&path_owned)?;
            let total_bytes = file.metadata()?.len();

            let mut hasher = Sha256::new();
            let mut buffer = vec![0u8; 1024 * 1024]; // 1MB chunks
            let mut bytes_processed = 0u64;

            // Initial progress
            let _ = tx_clone.blocking_send(place.progress(
                model_id,
                ShardProgress::Hashing {
                    percent: 0,
                    bytes_processed: 0,
                    total_bytes,
                },
            ));

            loop {
                let n = file.read(&mut buffer)?;
                if n == 0 {
                    break;
                }

                hasher.update(&buffer[..n]);
                bytes_processed += n as u64;

                // Report progress every ~100MB or at end
                if bytes_processed % (100 * 1024 * 1024) < (1024 * 1024)
                    || bytes_processed == total_bytes
                {
                    #[allow(
                        clippy::cast_possible_truncation,
                        clippy::cast_precision_loss,
                        clippy::cast_sign_loss
                    )]
                    let percent = ((bytes_processed as f64 / total_bytes as f64) * 100.0) as u8;

                    let _ = tx_clone.blocking_send(place.progress(
                        model_id,
                        ShardProgress::Hashing {
                            percent,
                            bytes_processed,
                            total_bytes,
                        },
                    ));
                }
            }

            Ok(format!("{:x}", hasher.finalize()))
        })
        .await;

        match result {
            Ok(Ok(computed_hash)) => {
                if computed_hash == *expected_oid {
                    ShardHealth::Healthy
                } else {
                    ShardHealth::Corrupt {
                        expected: expected_oid.clone(),
                        actual: computed_hash,
                    }
                }
            }
            Ok(Err(e)) => {
                tracing::error!(
                    model_id = model_id,
                    file_path = %file.file_path,
                    error = %e,
                    "Failed to compute hash"
                );
                ShardHealth::Missing
            }
            Err(e) => {
                tracing::error!(
                    model_id = model_id,
                    file_path = %file.file_path,
                    error = %e,
                    "Task panicked during hash computation"
                );
                ShardHealth::Missing
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model is verified once at a time, beside any other, and again as
    /// soon as the first is over.
    #[test]
    fn a_model_is_verified_once_at_a_time() {
        let verifying = Verifying::default();
        let first = verifying.begin(1).expect("nothing is verified");

        assert_eq!(
            verifying.begin(1).map(|_| ()),
            Err("Model 1 is already being verified".to_owned())
        );
        assert!(verifying.begin(2).is_ok());

        drop(first);
        assert!(verifying.begin(1).is_ok());
    }
}
