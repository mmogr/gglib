#![doc = include_str!("README.md")]
pub(crate) mod decoder;
pub(crate) mod encoder;
pub(crate) mod frames;
pub mod notice;
pub mod parser;

pub use decoder::{SseItem, SseStreamDecoder};
pub use encoder::{DONE_SENTINEL, SseEncoder};
pub use frames::{DataFrames, Event};
pub use parser::{completion_id, events_of};
