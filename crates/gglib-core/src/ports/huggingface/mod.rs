#![doc = include_str!("README.md")]
mod client;
mod download_group;
mod error;
#[cfg(any(test, feature = "test-utils"))]
pub mod fake_hub;
mod hub_count;
mod image_companions;
mod snapshot;
mod types;
mod variant_heads;
mod variant_match;
mod variants;

pub use client::{HUB_ROOT, HfClientPort, SNIFF_HEAD_BYTES, hub_file_url};
pub use download_group::{DownloadGroup, download_group, largest_projector, repository_projector};
pub use error::{HfPortError, HfPortResult, token_required_sentence};
pub use hub_count::{
    largest_named, named_parameters_b, names_contradict, plausible_total, sized_parameters_b,
};
pub use image_companions::{
    Companion, companions_among, companions_of, image_companions, image_family_of,
};
pub use snapshot::{RepoSnapshot, no_sha256_refusal};
pub use types::{
    HfFileInfo, HfModelKind, HfQuantInfo, HfRepoInfo, HfSearchOptions, HfSearchResult, HfSortField,
};
pub use variant_heads::{VARIANT_HEAD_BYTES, read_heads, read_roles, variant_head, variant_role};
pub use variant_match::{LabelMismatch, label_refusal, match_label, match_variant};
pub use variants::{
    HELPER_FILES_REFUSAL, hub_model_key, largest_weights, said_as_a_quantization, variant_key,
    variants_of,
};
