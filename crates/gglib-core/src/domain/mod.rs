#![doc = include_str!("README.md")]
pub(crate) mod admission;
pub mod agent;
pub mod attachment;
pub mod benchmark;
pub mod branching;
pub(crate) mod cache_budget;
pub mod capabilities;
pub mod capability_tags;
pub mod chat;
pub mod chat_export;
mod context_fit;
pub mod conversation_patch;
pub mod defect_counts;
pub mod defects;
mod defects_agent;
pub mod device_budget;
pub mod device_fit;
pub mod engine_pins;
pub mod figures;
mod file_type;
mod fit_sentence;
pub mod folder;
pub(crate) mod generation_config;
pub mod gguf;
pub mod hub_chats;
pub mod image_family;
#[cfg(test)]
pub(crate) mod image_family_goldens;
pub(crate) mod inference;
pub mod inference_profile;
pub mod intervention;
pub(crate) mod kv_estimate;
pub(crate) mod kv_memory;
pub mod launch_facts;
pub(crate) mod launch_narration;
pub mod launch_plan;
pub mod loop_guard_log;
mod machine;
pub mod mcp;
mod model;
mod model_detail;
mod model_file;
#[cfg(any(test, feature = "test-utils"))]
mod model_fixture;
pub(crate) mod model_naming;
pub(crate) mod model_sampling;
pub mod phone_fit;
pub(crate) mod query;
pub(crate) mod reasoning_effort;
pub mod recommendation;
pub(crate) mod residency;
pub mod revision;
pub mod runs;
pub(crate) mod runtime_capabilities;
mod runtime_kind;
pub(crate) mod sampling_discards;
pub(crate) mod sampling_provenance;
pub mod send_line;
mod server_config;
pub mod settings_edit;
pub(crate) mod shard_name;
pub mod slot_eviction;
pub mod state_words;
pub(crate) mod template_caps;
pub mod tensor_table;
pub mod thinking;
pub mod variant_fit;

// Re-export model types at the domain level for convenience
pub use machine::{Machine, ModelAction, ModelRef, UNNAMED_PAIRED, machine_name};
pub use model::{Model, ModelComponent, NO_HUB_LABEL, NewModel};
pub use model_detail::{ComponentLinkDto, ModelDetailDto, ModelLookup};
pub use model_file::{ModelFile, ModelFileRole, ModelFolder, NewModelFile, SameFile};
pub use revision::{Revision, RevisionKind};

// Re-export query types at the domain level for convenience
pub use query::{ModelListQuery, ModelSortBy, SortOrder, apply_query};

// Re-export benchmark types at the domain level for convenience
pub use benchmark::{
    BenchmarkEvent, BenchmarkModelResult, BenchmarkRun, BenchmarkRunStatus, BenchmarkRunType,
    CandidateSource, CompareConfig, GeneratedOutput, ModelBenchmarkSummary, ModelCompareResult,
    ModelPerfResult, PerfConfig, ScoreWeights, SweepSpec, TaskCategory, TaskSuite,
    TuneCandidateResult, TuneConfig, TuneTask, TuneTaskResult,
};

// Re-export inference types at the domain level for convenience
pub use capability_tags::is_reasoning;
pub use inference::{
    DefaultsOrigin, FieldIssue, InferenceConfig, ModelRungs, ModelSamplingContext,
};
pub use inference_profile::{InferenceProfile, builtin_templates};
pub use reasoning_effort::ReasoningEffort;

// Re-export sampling provenance types at the domain level for convenience
pub use sampling_discards::discarded_from_rung;
pub use sampling_provenance::{FieldSources, ParamSource, SamplingLayer, source_label};

// Re-export runtime (llama-server) capability detection at the domain level
pub use runtime_capabilities::{RuntimeCapabilities, RuntimeFlags};
pub use send_line::{ModelAbsence, NamedModel, send_line};
pub use state_words::{
    EndpointState, EngineState, KeyState, McpState, ModelsDirState, ReachState, ResidencyState,
};

// Re-export the template-capability self-report (ADR 0007) at the domain level
pub use template_caps::{
    Support, TemplateCaps, TemplateCapsState, preserve_reasoning_support, reasoning_effort_levels,
    reasoning_effort_rejected, reasoning_effort_support,
};

// Re-export KV estimation helpers at the domain level for convenience
pub use kv_estimate::{KvBytes, KvElemsPerToken, KvShape, SlidingWindow, estimate_kv_shape};

// Re-export KV memory-shape detection at the domain level for convenience
pub use kv_memory::{kv_cache_layer_count, kv_memory_is_partial};
pub use model_sampling::{
    MODEL_SAMPLING_KEYS, ModelSamplingDefault, ModelSamplingDefaults, SamplingOverride,
};

// Re-export launch narration types at the domain level for convenience
pub use launch_narration::{
    LaunchDecision, LaunchFit, LaunchNarration, format_gib, format_mib_as_gib,
};
pub use launch_plan::{
    ChoiceSource, CommandLine, ContextFit, LaunchArg, LaunchPlan, Unload, UnloadReason,
};

// Re-export the first-run model recommendation at the domain level.
pub use device_fit::{device_fit_verdict, fit_budget_from, fit_on_device, fit_or_undivided};
pub use recommendation::BUDGET_UTILISATION;
pub use recommendation::{
    BudgetSource, FitRule, Launching, PHONE_SHORTLIST, Recommendation, SizedAgainst, recommend,
    recommend_from,
};

// Re-export a model's fit on a phone at the domain level for convenience
pub use phone_fit::{FitVerdict, MissingInput, fit_verdict};
pub use variant_fit::VariantFit;

// Re-export admission-control telemetry at the domain level for convenience
pub use admission::{
    AdmissionSnapshot, GenerationSnapshot, QueuedModelSnapshot, RenderSnapshot,
    ResidentSlotSnapshot, SecondarySlotStatus, format_duration_secs,
};
pub use launch_facts::{LaunchFacts, flag_line, format_context};

// Re-export the second-VRAM-slot decision at the domain level for convenience
pub use residency::{
    RESIDENCY_UTILISATION, SecondarySlotDecision, SlotFootprint, decide_secondary_slot,
    decide_secondary_slot_for, secondary_headroom,
};
pub use server_config::ServerConfig;

// Re-export cache-RAM budget math at the domain level for convenience
pub use cache_budget::{
    CACHE_RAM_UNKNOWN_KV_ALLOWANCE_BYTES, CacheRamHealth, classify_cache_ram,
    compute_auto_cache_ram_mb,
};

// Re-export slot eviction helpers at the domain level for convenience
pub use slot_eviction::{SlotFileMeta, compute_auto_disk_budget_bytes, select_evictions};

// Re-export MCP types at the domain level for convenience
pub use mcp::{
    DeviceServers, McpEnvEntry, McpLifecycle, McpServer, McpServerConfig, McpServerStatus, McpTool,
    McpToolResult, NewMcpServer, ToolIndex,
};

// Re-export attachment types at the domain level for convenience
pub use attachment::{
    AttachmentBlob, AttachmentId, AttachmentInfo, AttachmentUpload, InvalidAttachmentId,
};

// Re-export chat types at the domain level for convenience
pub use chat::{
    Conversation, ConversationUpdate, Message, MessageRole, NewConversation, NewMessage,
};
pub use conversation_patch::ConversationSettingsPatch;
pub use settings_edit::SettingsEdit;
pub use thinking::Thinking;

// Re-export GGUF types at the domain level for convenience
pub use file_type::FileType;
pub use gguf::{
    CapabilityFlags, GgufCapabilities, GgufMetadata, GgufValue, HeadMetadata, RawMetadata,
};
pub use shard_name::is_shard_name;
pub use tensor_table::{TensorInfo, TensorPayload, TensorTable, WeightsFormat};

// Re-export image-model types at the domain level for convenience
pub use image_family::{
    ComponentRole, ComponentSpec, FlashAttention, ImageFamily, Placement, Recipe, Sampling,
    SizeRule, UnknownName,
};
pub use intervention::{Intervention, InterventionKind, Refusal};
pub use runtime_kind::RuntimeKind;

// Re-export model-naming types at the domain level for convenience
pub use model_naming::{
    LISTED_ID_SEPARATOR, ListedModel, ListedSuffix, NameSource, openai_model_ids, repo_short_name,
    resolve_listed_id, resolve_model_name, split_listed_id, strip_gguf_suffix,
};

// Re-export agent types at the domain level for convenience
pub use agent::{
    AGENT_EVENT_CHANNEL_CAPACITY, AgentConfig, AgentEvent, AgentMessage, AssistantContent,
    DEFAULT_MAX_ITERATIONS, DEFAULT_MAX_STAGNATION_STEPS, LlmStreamEvent, LoopDetector,
    MAX_ITERATIONS_CEILING, MAX_PARALLEL_TOOLS_CEILING, MAX_TOOL_TIMEOUT_MS_CEILING,
    StagnationDetector, ToolCall, ToolDefinition, ToolResult,
};

// Re-export capability types at the domain level for convenience
pub use capabilities::capabilities_from_architecture;
pub use capabilities::infer_from_chat_template;
pub use capabilities::{
    ChatMessage, MessageContent, ModelCapabilities, transform_messages_for_capabilities,
};
pub(crate) use context_fit::SECOND_RUNG;
pub use context_fit::{FitInputs, fit_context, fit_context_explained};
pub use generation_config::generation_config_candidates;
pub use generation_config::parse_generation_config;
pub(crate) use model::missing_roles;
pub use model_naming::declared_name;
