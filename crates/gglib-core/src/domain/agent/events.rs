//! [`AgentEvent`] and [`LlmStreamEvent`] — observable events in the agentic loop.

use serde::{Deserialize, Serialize};

use super::tool_call_writing::ToolCallWriting;
use super::tool_progress::{PreviewFrame, ToolStage};
use super::tool_types::{ToolCall, ToolResult};
use super::turn_usage::TurnUsage;

// =============================================================================
// Agent events (SSE stream units)
// =============================================================================

/// An observable event emitted by the agentic loop.
///
/// These events are the unit of SSE emission: every state change in the loop
/// produces exactly one variant. Axum SSE handlers serialise these to
/// `data: <json>\n\n` frames; CLI consumers may log or render them directly.
///
/// # Serde tag
///
/// `#[serde(tag = "type", rename_all = "snake_case")]` produces e.g.
/// `{"type":"tool_call_start","tool_call":{...}}`.
///
/// Read back from a run's logged frames by a client of the daemon's door
/// (`gglib chat`), which renders them as its own loop's. A
/// [`ToolPreview`](AgentEvent::ToolPreview) and
/// [`CompletionId`](AgentEvent::CompletionId) are never logged, so they are
/// never read back.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    /// An incremental text fragment from the model's response.
    TextDelta {
        /// The new text fragment (append to the current buffer).
        content: String,
    },

    /// An incremental reasoning/thinking fragment from the model (`CoT` tokens).
    ///
    /// Emitted by reasoning-capable models (e.g. `DeepSeek` R1, `QwQ`) that expose
    /// their chain-of-thought via a separate `reasoning_content` SSE field.
    /// These fragments are forwarded to the UI as they arrive and kept apart
    /// from the reply's text. The agent loop decides whether a step's
    /// reasoning goes back to the model on the run's later requests.
    ReasoningDelta {
        /// The new reasoning fragment (append to the current reasoning buffer).
        content: String,
    },

    /// The model has requested execution of a tool.
    ToolCallStart {
        /// The tool call that is about to be dispatched.
        tool_call: ToolCall,
        /// Human-readable tool name (prefix stripped, title-cased).
        display_name: String,
        /// One-line argument summary (e.g. file path, search pattern).
        args_summary: Option<String>,
        /// The name of the MCP server the tool belongs to, from its
        /// [`ToolDefinition::server`](super::tool_types::ToolDefinition::server).
        /// Absent for gglib's own tools, and when the servers cannot be read.
        #[serde(skip_serializing_if = "Option::is_none")]
        server: Option<String>,
    },

    /// A tool execution has completed (success or failure).
    ToolCallComplete {
        /// Name of the tool that was executed.
        tool_name: String,
        /// The outcome of the tool execution.
        result: ToolResult,
        /// Time spent waiting for a concurrency permit (semaphore), in milliseconds.
        wait_ms: u64,
        /// Wall-clock time taken to execute the tool after acquiring the permit,
        /// in milliseconds.
        execute_duration_ms: u64,
        /// Human-readable tool name (prefix stripped, title-cased).
        display_name: String,
        /// Human-readable duration (e.g. "125ms", "1.5s").
        duration_display: String,
    },

    /// How far the model has got writing a tool call: see [`ToolCallWriting`].
    ToolCallWriting(ToolCallWriting),

    /// How far a running tool has got, from its
    /// [`ToolProgressUpdate`](super::ToolProgressUpdate). Logged like any
    /// other event: a stage change, a new pass or a pass's last step at once,
    /// else at most once a second. A count the tool did not report is absent.
    ToolProgress {
        /// The call this reports on.
        tool_call_id: String,
        /// Where the tool has got to.
        stage: ToolStage,
        /// Which pass is running, 1-based.
        #[serde(skip_serializing_if = "Option::is_none")]
        pass: Option<u32>,
        /// Steps done in this pass.
        #[serde(skip_serializing_if = "Option::is_none")]
        done: Option<u32>,
        /// Steps this pass takes.
        #[serde(skip_serializing_if = "Option::is_none")]
        total: Option<u32>,
        /// Place in line while queued, 1 being next.
        #[serde(skip_serializing_if = "Option::is_none")]
        position: Option<u32>,
    },

    /// The latest preview of what a running tool is making.
    ///
    /// **Never logged.** A frame is tens of kilobytes and only the newest one
    /// matters, so a run keeps it beside its log, not in it, and a saved
    /// chat never holds one. Consumers show it and drop it when that call's
    /// [`ToolCallComplete`](AgentEvent::ToolCallComplete) arrives.
    #[serde(skip_deserializing)]
    ToolPreview {
        /// The call this frame belongs to.
        tool_call_id: String,
        /// The frame.
        frame: PreviewFrame,
    },

    /// Nothing can happen until something else is done: the model loaded,
    /// or an agent slot free. Sent again each second, so a person sees why
    /// the reply has not started.
    Waiting {
        /// What is being waited for.
        reason: WaitingFor,
        /// The step the work in the way last reported: always 0, since
        /// neither wait reports steps. Kept on the wire for readers that
        /// decode it.
        step: u32,
        /// How many steps that work takes: always 0.
        total: u32,
        /// This wait's place in line, 1 being next, for an agent slot;
        /// always 0 for a load, which waits in no line.
        position: u32,
        /// The name of the model being loaded, as the catalogue shows it.
        /// None for an agent slot.
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// How long the wait has taken so far, in milliseconds. It is sent
        /// again each second with this figure, so a client that joins
        /// part-way can say "Loading Qwen3-4B… 12 s".
        #[serde(skip_serializing_if = "Option::is_none")]
        elapsed_ms: Option<u64>,
        /// The wait as a person reads it, worded by
        /// [`waiting_sentence`](AgentEvent::waiting_sentence) when the frame
        /// was made: "Loading Qwen3-4B… 12 s". Every surface shows it
        /// verbatim. Absent from a frame logged before it was added, which
        /// a reader words from the fields above.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<String>,
    },

    /// The completion the reply's next frames belong to, as
    /// [`LlmStreamEvent::CompletionId`] reads it: what a press that ends the
    /// reply's thinking names.
    ///
    /// **Never logged.** A run keeps the newest beside its log, and a saved
    /// chat never holds one.
    #[serde(skip_deserializing)]
    CompletionId {
        /// llama-server's id for the reply.
        id: String,
    },

    /// A person wrapped up the reply's thinking: a press that ended it was
    /// taken (`POST /v1/chat/completions/control`). The model goes on from
    /// there, to its answer or to a tool call. Logged once per stretch of
    /// thinking it ended, as `{"type":"thinking_wrapped_up"}`, in a plain
    /// chat run's log among its chunks as in an agent run's.
    ThinkingWrappedUp,

    /// One full LLM→tool-execution cycle has completed.
    IterationComplete {
        /// The 1-based iteration index that just finished.
        iteration: usize,
        /// Number of tool calls executed during this iteration.
        tool_calls: usize,
    },

    /// The loop has concluded and produced a definitive answer.
    FinalAnswer {
        /// The complete final response text.
        content: String,
    },

    /// Prompt-processing progress from the LLM backend.
    ///
    /// Emitted during the pre-fill phase when llama-server is streaming
    /// `prompt_progress` frames.  Surfaces token-level progress so the UI
    /// can show "processing prompt: 2048 / 8192 tokens".
    PromptProgress {
        /// Number of tokens processed so far.
        processed: u32,
        /// Total number of tokens in the prompt.
        total: u32,
        /// Number of tokens served from KV cache (already processed).
        cached: u32,
        /// Elapsed wall-clock time in milliseconds since processing began.
        time_ms: u64,
    },

    /// How one model turn was made, once its stream has ended: see
    /// [`TurnUsage`]. Serialised flat, beside `"type": "turn_usage"`.
    TurnUsage(TurnUsage),

    /// A non-fatal system-level warning surfaced by the loop itself.
    ///
    /// Unlike [`AgentEvent::Error`], a `SystemWarning` does **not** terminate
    /// the loop — it informs the user that the loop encountered a recoverable
    /// condition (e.g. the model requested more parallel tool calls than the
    /// configured limit, and the loop is auto-retrying with a synthetic
    /// error fed back to the model).
    ///
    /// `suggested_action`, when present, contains an actionable hint the UI
    /// can render verbatim (e.g. a CLI command to permanently raise a limit).
    SystemWarning {
        /// Human-readable description of the recoverable condition.
        message: String,
        /// Optional actionable hint (e.g. CLI command) the UI can show to the
        /// user to permanently address the cause.
        #[serde(skip_serializing_if = "Option::is_none")]
        suggested_action: Option<String>,
    },

    /// A fatal error has terminated the loop.
    Error {
        /// Human-readable description of the failure.
        message: String,
        /// The code the model's endpoint refused the request with, as it
        /// wrote it, when that is what ended the loop. The run ends with
        /// the same code when it is one of gglib's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
}

/// What an [`AgentEvent::Waiting`] is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitingFor {
    /// The chat's model is being loaded.
    ModelLoad,
    /// Every agent loop slot is in use, and a paired device's run waits in
    /// line for one.
    AgentSlot,
}

// =============================================================================
// LLM stream events (consumed by LlmCompletionPort implementors)
// =============================================================================

/// A single event produced by a streaming LLM response.
///
/// These low-level events are the currency of [`crate::ports::LlmCompletionPort`];
/// they are parsed by adapter crates from raw SSE frames and handed to
/// `gglib-agent`'s stream collector, which:
///
/// - Forwards [`TextDelta`](LlmStreamEvent::TextDelta) items directly to the
///   caller's [`AgentEvent`] channel so text appears in real time.
/// - Accumulates [`ToolCallDelta`](LlmStreamEvent::ToolCallDelta) fragments
///   until the stream ends, then assembles them into [`ToolCall`] values.
/// - Waits for [`Done`](LlmStreamEvent::Done) before triggering tool execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmStreamEvent {
    /// An incremental text fragment from the model's response.
    TextDelta {
        /// The new text fragment (append to the running content buffer).
        content: String,
    },

    /// An incremental reasoning/thinking fragment (`CoT` tokens).
    ///
    /// Produced by reasoning-capable models (e.g. `DeepSeek` R1, `QwQ`) when
    /// llama-server is started with `--reasoning-format deepseek`.  The
    /// runtime adapter maps `delta["reasoning_content"]` frames to this
    /// variant; the stream collector forwards them as
    /// [`AgentEvent::ReasoningDelta`] and accumulates them in a buffer kept
    /// apart from `content`; the agent loop decides whether a step's
    /// reasoning is sent back to the model.
    ReasoningDelta {
        /// The new reasoning fragment (append to the current reasoning buffer).
        content: String,
    },

    /// An incremental fragment of a tool-call request.
    ///
    /// The adapter crate streams these before the model has finished
    /// generating the full arguments JSON. The stream collector accumulates
    /// all deltas for a given `index` into a single [`ToolCall`].
    ToolCallDelta {
        /// Zero-based index of the tool call within the current response.
        index: usize,
        /// Call identifier (only present in the first delta for this index).
        id: Option<String>,
        /// Tool name (only present in the first delta for this index).
        name: Option<String>,
        /// Partial arguments JSON string fragment (accumulate with `push_str`).
        arguments: Option<String>,
    },

    /// Prompt-processing progress from llama-server.
    ///
    /// Emitted when the request includes `return_progress: true`.  These
    /// frames arrive during the pre-fill phase (before any `TextDelta`),
    /// giving real-time visibility into how far along token ingestion is.
    PromptProgress {
        /// Number of tokens processed so far.
        processed: u32,
        /// Total number of tokens in the prompt.
        total: u32,
        /// Number of tokens served from KV cache (already processed).
        cached: u32,
        /// Elapsed wall-clock time in milliseconds since processing began.
        time_ms: u64,
    },

    /// Token usage totals for the completed response.
    ///
    /// Emitted when the request includes `stream_options.include_usage:
    /// true` (see `gglib_proxy`'s `inject_streaming_body_overrides`).
    /// Per the `OpenAI` streaming convention this arrives as a single
    /// trailing chunk with an empty/absent `choices` array, immediately
    /// before the `[DONE]` sentinel — never mixed with `TextDelta` or
    /// `ToolCallDelta` events. Consumers that care about real token counts
    /// (e.g. clients feeding a context-window UI widget) read this event;
    /// everyone else can ignore it.
    Usage {
        /// Number of tokens in the prompt.
        prompt_tokens: u32,
        /// Number of tokens generated in the completion.
        completion_tokens: u32,
        /// Total tokens (`prompt_tokens + completion_tokens`).
        total_tokens: u32,
        /// How many of `prompt_tokens` were served from the KV cache rather
        /// than re-processed, from `usage.prompt_tokens_details.cached_tokens`
        /// (llama.cpp's `n_prompt_tokens_cache`; the same figure it reports as
        /// `timings.cache_n`).
        ///
        /// `None` when the upstream omits the field — an older llama.cpp, or
        /// any other OpenAI-compatible server that doesn't report it. Absent
        /// and zero are deliberately distinct: zero means "nothing was
        /// reused", which is a real measurement, while `None` means "not
        /// reported" and must not be counted as a cache miss.
        cached_tokens: Option<u32>,
    },

    /// The completion the frames that follow belong to: llama-server's `id`
    /// for this reply, read from the frame ([`crate::sse::completion_id`]).
    ///
    /// Sent by [`crate::sse::SseStreamDecoder::feed_bytes`] before the first
    /// frame that carries an id, and again before each frame whose id is a
    /// new one, so the newest is always the id of the newest frame read. A
    /// frame with no id keeps the one before it. Never on the wire.
    CompletionId {
        /// The id, as the frame carries it.
        id: String,
    },

    /// How long the model spent writing: from the first generated token's
    /// arrival to the last, timed on the upstream's own stream.
    ///
    /// Sent at the stream's end by the agent path's adapter, and only when
    /// two or more tokens arrived; never on the wire.
    WritingTime {
        /// The time between the first token's arrival and the last's, in ms.
        ms: u64,
    },

    /// Signals the end of the stream.
    ///
    /// Every conforming stream must end with exactly one `Done` item.
    Done {
        /// The OpenAI-compatible finish reason (e.g. `"stop"`, `"tool_calls"`,
        /// `"length"`), or `None` when the upstream never reported one.
        ///
        /// `None` is load-bearing and must not be collapsed to `"stop"`. A
        /// stream that ends without a finish reason ended *abnormally* — the
        /// process died, the connection broke, the sentinel arrived with no
        /// terminating chunk. Reporting that as a clean stop relabels a
        /// truncation as a complete answer, which is exactly the fact any
        /// truncation counter needs to see. `null` is the spec-legal way to
        /// say "not known"; inventing a value is not.
        finish_reason: Option<String>,
    },

    /// An upstream error reported inline, mid-stream.
    ///
    /// Some OpenAI-compatible servers (including llama.cpp) can emit a bare
    /// `{"error": {...}}` frame in the middle of an otherwise-successful SSE
    /// response — e.g. a context-length overflow discovered only once
    /// generation is underway — rather than failing the initial HTTP
    /// response. Without special handling this frame carries no `choices`
    /// array and would otherwise be silently discarded by parsers that treat
    /// "no choices" as an empty keepalive/heartbeat frame.
    ///
    /// `error_type` and `code` default to `"server_error"`/`"upstream_error"`
    /// respectively when the upstream frame omits them or gives no string,
    /// as the proxy's error before a reply does (`gglib_proxy`'s
    /// `sse_stream`).
    UpstreamError {
        /// Human-readable error message.
        message: String,
        /// Upstream `error.type` (or `"server_error"` if absent).
        error_type: String,
        /// Upstream `error.code` (or `"upstream_error"` if absent).
        code: String,
    },
}

// =============================================================================
// Channel sizing
// =============================================================================

/// [`tokio::sync::mpsc`] channel capacity for streaming [`AgentEvent`]s
/// produced by a single [`crate::ports::AgentLoopPort::run`] call.
///
/// Sized so that a full run at the **maximum ceiling configuration**
/// (`MAX_ITERATIONS_CEILING` × (`MAX_PARALLEL_TOOLS_CEILING` × 2 + 1) + 1
/// structural events ≈ 5 051 with `MAX_ITERATIONS_CEILING = 50` and
/// `MAX_PARALLEL_TOOLS_CEILING = 50`) fits without back-pressure on the hot
/// streaming path.  Any value ≥ 5 051 satisfies the structural ceiling test;
/// 8 192 leaves comfortable headroom for `TextDelta` bursts.
///
/// Filling the channel causes `tx.send().await` to back-pressure on every
/// token, with measurable latency impact, so the constant is set well above
/// the hard floor.
///
/// 8 192 fits comfortably in under a megabyte of memory per active agent
/// session.
///
/// All callers (SSE handlers, CLI REPL) should use this constant instead of
/// a magic literal.
pub const AGENT_EVENT_CHANNEL_CAPACITY: usize = 8_192;

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
