#![doc = include_str!(concat!(env!("OUT_DIR"), "/README_GENERATED.md"))]
//! - `resolver` - `HuggingFace` file resolution

// Re-export core types for convenience
pub use gglib_core::download::{
    DownloadError, DownloadEvent, DownloadId, DownloadOutcome, DownloadPhase, DownloadRow,
    FinishedDownload, QueueSnapshot, ShardInfo,
};
pub use gglib_core::ports::{
    CompletedDownload, DownloadManagerConfig, DownloadManagerPort, ModelRegistrarPort,
};

// Internal modules (pub(crate) to keep implementation private)
mod cached_hub;
pub(crate) mod executor;
mod meter;
pub(crate) mod queue;
mod resolver;
mod solo;
mod variant_reader;

// Quantization selection service
mod quant_selector;

// CLI execution module (the update check and the upgrade's download)
pub mod cli_exec;

// Public API - modular download manager
mod manager;

#[cfg(test)]
mod test_hub;

pub use manager::{DownloadManagerDeps, build_download_manager};
pub use picked::download_pick;

// The variant a download takes with none asked, for a listing to mark
mod picked;
