#![doc = include_str!("README.md")]
pub mod auto_pick;
pub(crate) mod completion;
pub(crate) mod error_class;
pub(crate) mod errors;
pub(crate) mod events;
pub(crate) mod file_role;
pub(crate) mod format;
pub mod queue;
pub(crate) mod rate;
pub(crate) mod row;
pub(crate) mod shard_info;
pub(crate) mod throttle;
pub(crate) mod types;

// Re-export commonly used types
pub use auto_pick::{
    Contender, Fit, FitJudge, HeadFacts, LoadFit, MemoryFit, NoWeights, Pick, PickReason,
    VariantReader, pick_variant,
};
pub use completion::{
    AttemptCounts, CompletionDetail, CompletionKey, CompletionKind, QueueRunSummary,
};
pub use error_class::{ErrorClass, names_no_space};
pub use errors::DownloadError;
pub use events::DownloadEvent;
pub use file_role::GgufFileRole;
pub use format::{format_duration, format_rate, format_size};
pub use queue::{DownloadOutcome, FINISHED_LIMIT, FinishedDownload, QueueSnapshot};
pub use rate::RateEstimator;
pub use row::{
    DownloadPhase, DownloadRow, DownloadRowText, FilePlace, RowFacts, STATUS_DOWNLOADING,
    download_title, row,
};
pub use shard_info::ShardInfo;
pub use throttle::ProgressThrottle;
pub use types::DownloadId;
