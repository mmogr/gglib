//! Model management subcommands.
//!
//! This module defines the model CRUD, verification, download, and
//! `HuggingFace` discovery commands that live under `gglib model <sub>`.

use clap::Subcommand;

use crate::component_args::ComponentArgs;
use crate::model_list_args::ListArgs;
use crate::model_sort::{CliBrowseCategory, CliHubSort};
use crate::presentation::capability_flags::capability_names;
use crate::projector_args::ProjectorArgs;
use crate::remote_flag::RemoteFlag;

/// Model management commands.
///
/// Covers the full lifecycle of GGUF models: adding, listing, removing,
/// updating metadata, downloading from `HuggingFace`, verifying integrity,
/// and repairing corrupt files.
// `Update` carries one optional flag per inference parameter and dwarfs the
// other variants. That is fine here: exactly one value of this enum ever
// exists, parsed once at startup and consumed immediately, so the size
// asymmetry boxing would fix costs nothing to keep and boxing would cost
// every field access a level of indirection in the handler.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
pub enum ModelCommand {
    /// Add a GGUF model to the database
    Add {
        /// Path to GGUF file to add
        file_path: String,

        /// Re-import a file already in the library, re-deriving its detected
        /// metadata from the file
        ///
        /// Replaces tags and capabilities — including with nothing, so these
        /// can be cleared. Updates quantization, context
        /// length and the expert counts only where a value is newly detected;
        /// a stored one is never emptied. Re-reads each key of the file's
        /// header, keeping keys added with `model update --metadata`.
        /// `gglib model retag` rebuilds only tags, so this is the wider of the
        /// two.
        ///
        /// The model keeps its id, and its name, parameter count and
        /// architecture are left exactly as stored — those columns are not
        /// part of the upsert at all.
        #[arg(long = "reimport")]
        reimport: bool,
        /// Parameter count (in billions), so it is not asked
        ///
        /// Without it, a terminal is asked, offering the count the file
        /// gives; with no terminal, that count is taken, and an add of a file
        /// that gives none is refused.
        #[arg(long, conflicts_with = "reimport")]
        param_count: Option<f64>,
        /// An image model's components, linked once the file is added.
        #[command(flatten)]
        components: ComponentArgs,
    },

    /// List GGUF models in the database
    List(ListArgs),

    /// Remove a GGUF model from the database
    Remove {
        /// Name or ID of the model to remove
        identifier: String,
        /// Answer yes to the confirmation, so nothing is asked
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Update model metadata in the database
    Update {
        /// Name or ID of the model to update
        identifier: String,
        /// New name for the model
        #[arg(long)]
        name: Option<String>,
        /// Update parameter count (in billions)
        #[arg(long)]
        param_count: Option<f64>,
        /// Update architecture
        #[arg(long)]
        architecture: Option<String>,
        /// Update quantization type
        #[arg(long)]
        quantization: Option<String>,
        /// Overwrite the stored trained context length (the model's window,
        /// not the size it is served at)
        #[arg(long)]
        context_length: Option<u64>,
        /// Add or update metadata (format: key=value)
        #[arg(long, action = clap::ArgAction::Append)]
        metadata: Vec<String>,
        /// Remove specific metadata keys (comma-separated)
        #[arg(long)]
        remove_metadata: Option<String>,
        /// Replace entire metadata instead of merging
        #[arg(long)]
        replace_metadata: bool,
        /// Set default temperature for this model (0.0-2.0)
        #[arg(long)]
        temperature: Option<f32>,
        /// Set default top-p for this model (0.0-1.0)
        #[arg(long = "top-p")]
        top_p: Option<f32>,
        /// Set default top-k for this model
        #[arg(long = "top-k")]
        top_k: Option<i32>,
        /// Set default max-tokens for this model
        #[arg(long = "max-tokens")]
        max_tokens: Option<u32>,
        /// Set default repeat-penalty for this model
        #[arg(long = "repeat-penalty")]
        repeat_penalty: Option<f32>,
        /// Set default presence-penalty for this model (0.0 = disabled, 1.5 = recommended for reasoning models)
        #[arg(long = "presence-penalty")]
        presence_penalty: Option<f32>,
        /// Set default min-p sampling threshold for this model (0.0 = disabled)
        #[arg(long = "min-p")]
        min_p: Option<f32>,
        /// Set default frequency penalty for this model (0.0 = disabled,
        /// negative encourages reuse; llama.cpp default 0.0)
        #[arg(long = "frequency-penalty")]
        frequency_penalty: Option<f32>,
        /// Set default DRY repetition penalty strength (0.0 = disabled)
        #[arg(long = "dry-multiplier")]
        dry_multiplier: Option<f32>,
        /// Set default DRY penalty base (llama.cpp default 1.75)
        #[arg(long = "dry-base")]
        dry_base: Option<f32>,
        /// Set tokens of repeat DRY tolerates before penalising (default 2)
        #[arg(long = "dry-allowed-length")]
        dry_allowed_length: Option<i32>,
        /// Set the DRY lookback window in tokens; 0 disables (default 64)
        #[arg(long = "dry-penalty-last-n")]
        dry_penalty_last_n: Option<i32>,
        /// Set the dynamic-temperature half-range; 0.0 disables (llama.cpp default 0.0)
        #[arg(long = "dynatemp-range")]
        dynatemp_range: Option<f32>,
        /// Set the dynamic-temperature exponent; inert without a range (llama.cpp default 1.0)
        #[arg(long = "dynatemp-exponent")]
        dynatemp_exponent: Option<f32>,
        /// Set top-n-sigma logit truncation; -1.0 disables (llama.cpp default -1.0)
        #[arg(long = "top-n-sigma")]
        top_n_sigma: Option<f32>,
        /// Set the default reasoning effort: minimal, low, medium, high, xhigh, max.
        ///
        /// Applies only to models whose chat template declares that it reads
        /// the variable; on any other model it is still sent and the template
        /// ignores it. A level the template rejects is stored, and llama-server
        /// answers a request that carries it with an error. There is no `none`
        /// — pass `--reasoning-budget-tokens 0` to stop thinking.
        #[arg(long = "reasoning-effort", value_parser = crate::reasoning_args::parse_effort)]
        reasoning_effort: Option<gglib_core::domain::ReasoningEffort>,
        /// Set the default thinking-token ceiling; -1 defers to the launch
        /// default, 0 stops thinking. Enforced by llama.cpp on every model.
        // `allow_hyphen_values` so the documented `-1` parses; see `SamplingArgs`.
        #[arg(
            long = "reasoning-budget-tokens",
            allow_hyphen_values = true,
            value_parser = crate::reasoning_args::parse_budget
        )]
        reasoning_budget_tokens: Option<i32>,
        /// Clear one inference parameter so it falls through to the layers
        /// below again. Repeatable, e.g. `--unset top-k --unset min-p`.
        ///
        /// Takes any parameter this command can set, named as its flag
        /// (`top-k` or `top_k`). `--clear-inference-defaults` is the
        /// all-or-nothing version; without this flag, dialling one parameter
        /// back to unset was inexpressible.
        #[arg(long, value_name = "PARAM", action = clap::ArgAction::Append)]
        unset: Vec<String>,
        /// Clear all inference parameter defaults (revert to inherit mode)
        #[arg(long)]
        clear_inference_defaults: bool,
        /// This model's own Jinja default: `on` sends --jinja at every
        /// launch, `off` sends --no-jinja, `auto` leaves it to the tags and
        /// llama-server. A launch's own --jinja outranks it.
        #[arg(long, value_name = "auto|on|off", value_parser = ["auto", "on", "off"])]
        jinja: Option<String>,
        /// This model's own speculative-decoding default: `on` drafts with
        /// the default counts, `off` never drafts, `auto` leaves it to the
        /// mtp tag. A launch's own --mtp-draft-n-max outranks it.
        #[arg(long, value_name = "auto|on|off", value_parser = ["auto", "on", "off"])]
        mtp: Option<String>,
        /// Show preview without applying changes
        #[arg(long)]
        dry_run: bool,
        /// Answer yes to the confirmation, so nothing is asked
        #[arg(short = 'y', long)]
        yes: bool,
        #[command(flatten)]
        projector: ProjectorArgs,
        #[command(flatten)]
        components: ComponentArgs,
    },

    /// Re-derive auto-tags for installed models from their persisted GGUF metadata.
    ///
    /// Use this after upgrading gglib to backfill auto-tags a newer release
    /// detects on models that were imported under an older one.
    ///
    /// By default the operation is **additive**: new tags are appended,
    /// nothing is ever removed, and user-curated tags are left alone.
    /// Pass `--full` to drop and re-derive every tag in the auto-generated
    /// namespace (the capability tags) — user tags outside that namespace are
    /// still preserved.
    Retag {
        /// Retag a single model by id, name, or HF identifier. Omit with
        /// `--all` to retag every model in the catalog.
        identifier: Option<String>,
        /// Retag every model in the catalog.
        #[arg(long)]
        all: bool,
        /// Drop and re-derive every auto-generated tag instead of merely
        /// appending missing ones.
        #[arg(long)]
        full: bool,
    },

    /// Verify model integrity by computing SHA256 hashes
    Verify {
        /// Name or ID of the model to verify
        identifier: String,
        /// Show detailed progress for each shard
        #[arg(long = "per-shard")]
        per_shard: bool,
    },

    /// Repair a corrupt model by re-downloading failed shards
    Repair {
        /// Name or ID of the model to repair
        identifier: String,
        /// Specific file indices to repair, as verify lists them (comma-separated, e.g., "0,2,5")
        #[arg(long)]
        shards: Option<String>,
        /// Answer yes to the confirmation, so nothing is asked
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Download a GGUF model from `HuggingFace` Hub.
    ///
    /// Routes through the shared download queue (same path as the GUI), so
    /// progress is rendered in the terminal and multiple models can be added
    /// interactively while a download is in flight.
    ///
    /// In a TTY, press **a** to add another model to the queue. Press
    /// **q** / `Esc` / `Ctrl-C` once to drain (active downloads keep
    /// running, hint becomes `Draining... press q again to force quit`);
    /// press it again to cancel all in-flight jobs and exit.
    ///
    /// While a download is in flight the bar surfaces the lifecycle phase:
    /// `Downloading` → `Finalizing` (gathering HF metadata) → `Registering`
    /// (writing model row) → terminal `Completed` / `Failed` / `Cancelled`.
    ///
    /// An image model's download brings the companions its family draws
    /// with. Before it is queued the command names them, with their sizes,
    /// those already here and the bytes to fetch; at the end it says which
    /// were linked and why any was not.
    Download {
        /// `HuggingFace` model repository (e.g., "bartowski/Qwen2.5-7B-Instruct-GGUF")
        model_id: String,
        /// Specific quantization to download (e.g., "`Q4_K_M`", "F16", or an
        /// Unsloth Dynamic quant like "UD-Q4_K_M")
        #[arg(short, long)]
        quantization: Option<String>,
        /// List available quantizations for the model, and download nothing.
        ///
        /// A private repository needs `HF_TOKEN` set in this shell. A download
        /// runs on the daemon, which reads `HF_TOKEN` where it started, once,
        /// as it starts.
        #[arg(long)]
        list_quants: bool,
    },

    /// Check for updates to downloaded models
    #[command(group(clap::ArgGroup::new("which").required(true).args(["identifier", "all"])))]
    CheckUpdates {
        /// Name or ID of the model to check
        identifier: Option<String>,
        /// Check all models
        #[arg(long)]
        all: bool,
    },

    /// Upgrade a model to the latest version
    Upgrade {
        /// Name or ID of the model to upgrade
        identifier: String,
        /// Answer yes to the confirmation, so nothing is asked
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Search `HuggingFace` Hub for GGUF models
    Search {
        /// Search query (model name, author, or keywords)
        query: String,
        /// Limit number of results
        #[arg(short = 'n', long, default_value = "10")]
        limit: u32,
        /// What to sort the results by
        #[arg(long, value_enum, default_value_t)]
        sort: CliHubSort,
        /// Search for image models (text-to-image GGUF repositories) in
        /// place of models that chat
        #[arg(long)]
        images: bool,
    },

    /// Browse popular GGUF models on `HuggingFace` Hub
    Browse {
        /// Category to browse
        #[arg(value_enum, default_value_t)]
        category: CliBrowseCategory,
        /// Limit number of results
        #[arg(short = 'n', long, default_value = "20")]
        limit: u32,
        /// Filter by model size (e.g., "7B", "13B", "70B")
        #[arg(long)]
        size: Option<String>,
        /// Browse image models (text-to-image GGUF repositories) in place of
        /// models that chat
        #[arg(long)]
        images: bool,
    },

    /// View or override a model's capability flags.
    ///
    /// Capabilities control how gglib preprocesses requests before they reach
    /// the model (strict-turn coalescing, system-role conversion, etc.).  They
    /// are guessed at import time from the GGUF's chat template and
    /// `general.architecture` field.  When llama-server launches a model on
    /// this machine, its own answer becomes the tool flag (the first time, and
    /// whenever it changes) until you set it, and a model whose tool flag is
    /// off is sent no tools by any client.  Use this command when
    /// auto-detection produces the wrong result for a specific build.
    ///
    /// Without any flag arguments the command prints the current capabilities.
    ///
    /// # Example
    ///
    /// Force strict-turn coalescing on for a model whose GGUF was stripped:
    ///
    ///   gglib model capabilities 3 --set requires-strict-turns
    ///
    /// Disable reasoning output processing:
    ///
    ///   gglib model capabilities 3 --unset supports-reasoning
    Capabilities {
        /// Name or ID of the model to inspect or modify
        identifier: String,
        /// Set a capability flag (can be repeated).
        #[arg(long = "set", value_name = "FLAG", action = clap::ArgAction::Append)]
        #[arg(value_parser = capability_names())]
        set: Vec<String>,
        /// Clear a capability flag (can be repeated).
        #[arg(long = "unset", value_name = "FLAG", action = clap::ArgAction::Append)]
        #[arg(value_parser = capability_names())]
        unset: Vec<String>,
    },

    /// Display full details for a single model.
    ///
    /// Shows every piece of stored information: architecture, quantization,
    /// context length, `MoE` topology, `HuggingFace` provenance, capability flags,
    /// inference defaults, and timestamps, and for an image model its family
    /// and each component, linked or missing; with --remote, of the paired
    /// machine's.
    ///
    /// # Examples
    ///
    ///   gglib model inspect 3
    ///   gglib model inspect "Llama-3-8B"
    ///   gglib model inspect 3 --metadata   # include raw GGUF key-value pairs
    ///   gglib model inspect 3 --json       # machine-readable JSON output
    Inspect {
        /// Name or ID of the model to inspect (with --remote, the paired machine's)
        identifier: String,
        /// Include raw GGUF key-value metadata in the output
        #[arg(long)]
        metadata: bool,
        /// Output as JSON instead of human-readable format
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        remote: RemoteFlag,
    },

    /// Show every resolved inference parameter and which layer supplied it.
    ///
    /// Sampling resolves through a five-level hierarchy — request parameters,
    /// the selected profile, per-model defaults, global settings, and the
    /// model's recipe — under two rules that are hard to predict from the
    /// numbers alone.  Parameters tuned against a temperature never come from
    /// a layer beneath the one that set it, and a model's recipe ranks below
    /// global settings because no person here chose it.  This command shows
    /// the outcome of both.
    ///
    /// # Examples
    ///
    ///   gglib model explain 3
    ///   gglib model explain "Qwen3-30B"
    ///   gglib model explain 3 --profile coding   # how a profile changes it
    Explain {
        /// Name or ID of the model to explain
        identifier: String,
        /// Resolve as if this named profile were selected.
        ///
        /// Profiles are managed with `gglib config profile`.
        #[arg(long, value_name = "NAME")]
        profile: Option<String>,
    },

    /// Load a model into memory on the daemon, as the app's Load does.
    ///
    /// The daemon starts the model's server (llama-server, or sd-server
    /// for an image model) and keeps it resident after this command
    /// returns; `gglib model list` shows it serving. A model already
    /// loaded is reused. With --pin the endpoint is pinned to the model
    /// first, as `gglib serve` pins it, and then the model is loaded.
    ///
    /// # Examples
    ///
    ///   gglib model load 3
    ///   gglib model load "Qwen3-30B" --context-size 32768
    ///   gglib model load 3 --pin          # and pin the endpoint to it
    Load {
        /// Name or ID of the model to load
        identifier: String,
        /// Context size to serve at: a number of tokens, or `max` for the
        /// model's trained window. Omitted, the daemon fits it.
        #[arg(short = 'c', long = "context-size", value_name = "N|max")]
        context: Option<String>,
        /// Pin the endpoint to this model first: every request for another
        /// model is refused while the pin holds.
        #[arg(long)]
        pin: bool,
        /// With --pin, switch an endpoint that is on otherwise without asking.
        ///
        /// Switching it cuts off the clients connected now, so --pin asks
        /// first, as `gglib serve` does. Without -y, a run that is not in a
        /// terminal changes and loads nothing.
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Unload a model from memory on the daemon, as the app's Unload does.
    ///
    /// # Examples
    ///
    ///   gglib model unload 3
    Unload {
        /// Name or ID of the model to unload
        identifier: String,
    },
}
