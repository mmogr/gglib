#![doc = include_str!(concat!(env!("OUT_DIR"), "/README_GENERATED.md"))]

pub mod access;
pub mod cache_config;
pub mod cache_metrics;
pub mod contracts;
pub(crate) mod cors;
pub mod debug_switches;
pub mod domain;
pub mod download;
pub mod events;
pub mod hf_token;
pub mod host;
pub mod hub_limit;
pub mod is_local_origin;
#[cfg(any(test, feature = "test-utils"))]
pub mod log_capture;
pub mod normalize;
pub mod parse_fault;
pub mod paths;
pub mod ports;
pub mod request_pipeline;
pub mod retry;
pub mod secret;
pub mod server_config;
pub mod services;
pub mod settings;
pub mod sse;
pub mod telemetry;
pub mod utils;

// Re-export commonly used types for convenience
pub use access::{ApiKeySource, DevicePorts, ProxyAccessConfig};
pub use cors::CorsConfig;
pub use domain::{
    AGENT_EVENT_CHANNEL_CAPACITY, AgentConfig, AgentEvent, AgentMessage, AssistantContent,
    ChatMessage, Conversation, ConversationUpdate, DEFAULT_MAX_ITERATIONS,
    DEFAULT_MAX_STAGNATION_STEPS, DeviceServers, LlmStreamEvent, LoopDetector,
    MAX_ITERATIONS_CEILING, MAX_PARALLEL_TOOLS_CEILING, MAX_TOOL_TIMEOUT_MS_CEILING, McpEnvEntry,
    McpLifecycle, McpServer, McpServerConfig, McpServerStatus, McpTool, McpToolResult, Message,
    MessageContent, MessageRole, Model, ModelCapabilities, NameSource, NewConversation,
    NewMcpServer, NewMessage, NewModel, StagnationDetector, ToolCall, ToolDefinition, ToolIndex,
    ToolResult, repo_short_name, resolve_model_name, strip_gguf_suffix,
    transform_messages_for_capabilities,
};
pub use download::{
    AttemptCounts, CompletionDetail, CompletionKey, CompletionKind, DownloadError, DownloadEvent,
    DownloadId, DownloadOutcome, DownloadPhase, DownloadRow, DownloadRowText, FinishedDownload,
    GgufFileRole, QueueRunSummary, QueueSnapshot, ShardInfo,
};
pub use events::{AppEvent, ModelSummary};
pub use ports::{
    AgentError, AgentLoopPort, AgentRunOutput, AppEventEmitter, ChatHistoryError,
    ChatHistoryRepository, CompletedDownload, CoreError, DownloadManagerConfig,
    DownloadManagerPort, EmptyToolExecutor, FilteredToolExecutor, GgufCapabilities, GgufMetadata,
    GgufParseError, GgufParserPort, HeadMetadata, HfClientPort, HfFileInfo, HfPortError,
    HfQuantInfo, HfRepoInfo, HfSearchOptions, HfSearchResult, JinjaMode, LlmCompletionPort,
    McpRepositoryError, McpServerRepository, McpServiceError, ModelRegistrarPort, ModelRepository,
    NoopEmitter, NoopGgufParser, ProcessHandle, QuantizationResolver, Repos, RepositoryError,
    Resolution, ResolvedFile, ServerConfig, SettingsRepository, ToolExecutorPort, UsageSink,
};
pub use services::{ChatHistoryService, ModelRegistrar};
pub use settings::{
    DEFAULT_CONTEXT_SIZE, DEFAULT_DAEMON_PORT, DEFAULT_LLAMA_BASE_PORT, DEFAULT_PROXY_PORT,
    DEFAULT_REMOTE_PORT, Device, RemotePairing, RemoteServe, Settings, SettingsUpdate, daemon_port,
    validate_settings,
};

// Re-export origin validation utility
pub use is_local_origin::is_local_origin;

// Re-export timing utility
pub use utils::timing::{elapsed_ms, format_duration_human};

pub use paths::{
    ModelsDirSource, PathError, data_root, database_path, default_models_dir, ensure_directory,
    llama_config_path, llama_cpp_dir, llama_server_path, resolve_models_dir, resource_root,
    set_models_dir,
};
