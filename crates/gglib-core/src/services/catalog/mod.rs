#![doc = include_str!("README.md")]
mod port;
mod shards;

pub use port::{CatalogPortImpl, model_to_launch_spec};
pub use shards::{first_shard_path, resident_bytes, total_model_bytes, weights_paths};
