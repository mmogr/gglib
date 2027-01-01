#![doc = include_str!("README.md")]

pub(crate) mod capability_flags;
pub(crate) mod explain_display;
pub(crate) mod inspect_display;
pub(crate) mod launch_display;
pub(crate) mod model_display;
pub(crate) mod sampling_values;
pub(crate) mod state_words;
pub(crate) mod status_line;
pub(crate) mod style;
pub(crate) mod table_layout;
pub(crate) mod tables;
pub(crate) mod terminal;

// Re-export commonly used items
pub(crate) use model_display::{ModelSummaryOpts, display_model_summary};
pub(crate) use tables::{
    format_number, format_params, format_relative_time, short_sha, shown_title, truncate_string,
    truncate_with,
};
