#![doc = include_str!("README.md")]
mod api;
mod exec;
mod types;
mod utils;

pub use api::stored_variant_label;
pub use exec::{check_update, update_model};
pub use types::*;

// A file's progress as every download path reports it, the readings a
// transport hands in, and the notes that stand in for progress.
pub use crate::executor::{
    FileProgress, NoticeCallback, ProgressCallback, RawCallback, RawProgress,
};

// The row of a download fetched without the queue, for whoever draws it.
pub use crate::solo::RowCallback;
