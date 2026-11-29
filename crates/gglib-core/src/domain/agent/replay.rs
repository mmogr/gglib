//! A reply's saved rows, rebuilt from the events it logged.
//!
//! An agent run, and a turn of the CLI's chat, logs each
//! [`AgentEvent`](super::AgentEvent) as its JSON frame. Once it ends,
//! whatever the end, those frames are all there is of the reply: the loop's
//! own history is pruned to its context budget and carries no reasoning, and
//! a cancelled or failed loop returns none. So the rows are rebuilt from the
//! frames: one assistant row per model turn (its text, its tool calls, its
//! reasoning) followed by one tool row per result, each in the shape
//! [`to_new_message`] gives a message, a tool row with the ids of the images
//! its result made. Each saved call keeps the name its start showed it by
//! and the MCP server it went to, beside the call in `tool_calls`.
//!
//! A turn whose thinking a person wrapped up (it logged `thinking_wrapped_up`)
//! has its assistant row say so ([`THINKING_WRAPPED_UP_KEY`]).
//!
//! Only the fields read here are parsed, so a frame this does not know is
//! skipped rather than failing the whole transcript.

use serde::Deserialize;
use serde_json::{Map, Value};

use super::messages::{AgentMessage, AssistantContent};
use super::tool_types::{ToolCall, ToolResult};
use super::transcript::to_new_message;
use super::turn_usage::TurnUsage;
use crate::domain::chat::NewMessage;
use crate::domain::figures::tokens_per_second;

/// The metadata key the chat page reads an assistant row's reasoning from.
pub const THINKING_KEY: &str = "thinking";

/// The metadata key the chat page reads how long a turn thought from, in
/// seconds: from its first reasoning event to its last, as they were logged.
pub const THINKING_DURATION_KEY: &str = "thinkingDurationSeconds";

/// The metadata keys that say how an assistant row's turn was made.
///
/// Each is set only when the turn's [`TurnUsage`] had it: the model's name
/// and quantisation, tokens read, of them from the cache, tokens written,
/// how long the turn took and spent writing, in ms, how fast it wrote
/// ([`TurnUsage::tokens_per_second`]), the paired device whose
/// turn it answered, why it stopped, and its [`ContextReading`](super::ContextReading):
/// the context's size and the earlier messages missing from its request.
/// A device's own message row carries `device` too.
pub const MADE_KEYS: MadeKeys = MadeKeys {
    model: "modelName",
    quantization: "modelQuantization",
    prompt_tokens: "promptTokens",
    cached_tokens: "cachedTokens",
    completion_tokens: "completionTokens",
    duration_ms: "turnDurationMs",
    writing_ms: "writingDurationMs",
    tokens_per_second: "tokensPerSecond",
    device: "device",
    finish_reason: "finishReason",
    context_size: "contextSize",
    trimmed_messages: "trimmedMessages",
};

/// The names of [`MADE_KEYS`], one per figure a [`TurnUsage`] carries.
pub struct MadeKeys {
    pub model: &'static str,
    pub quantization: &'static str,
    pub prompt_tokens: &'static str,
    pub cached_tokens: &'static str,
    pub completion_tokens: &'static str,
    pub duration_ms: &'static str,
    pub writing_ms: &'static str,
    pub tokens_per_second: &'static str,
    pub device: &'static str,
    pub finish_reason: &'static str,
    pub context_size: &'static str,
    pub trimmed_messages: &'static str,
}

/// The metadata key set to `true` on an assistant row whose thinking a person
/// wrapped up.
///
/// Its turn logged `thinking_wrapped_up`, and the chat page says so on the
/// row's thinking fold. Absent on a row that was not wrapped up.
pub const THINKING_WRAPPED_UP_KEY: &str = "thinkingWrappedUp";

/// The metadata key set to `true` on the last assistant row of a reply that
/// did not finish: its run was cancelled or failed.
pub const INCOMPLETE_KEY: &str = "incomplete";

/// A tool row's content for a call the reply stopped before answering, so
/// no saved call is left without its answer when the history is sent back.
pub const UNFINISHED_TOOL_CALL: &str = "The tool call did not finish: the reply stopped first.";

/// The keys a saved call's entry in `tool_calls` keeps beside the call: the
/// name its start showed it by, and the MCP server it went to, left out
/// when the start named none.
const CALL_DISPLAY_NAME_KEY: &str = "display_name";
const CALL_SERVER_KEY: &str = "server";

/// The parts of a logged event the rows are made from.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Logged {
    TextDelta {
        content: String,
    },
    ReasoningDelta {
        content: String,
    },
    ToolCallStart(Started),
    ToolCallComplete {
        result: ToolResult,
    },
    IterationComplete {},
    TurnUsage(TurnUsage),
    FinalAnswer {
        content: String,
    },
    ThinkingWrappedUp,
    #[serde(other)]
    Other,
}

/// A call as its start logged it, with the name it was shown by and the MCP
/// server it went to, which gglib's own tools have none of.
#[derive(Deserialize)]
struct Started {
    tool_call: ToolCall,
    display_name: String,
    #[serde(default)]
    server: Option<String>,
}

/// One model turn as it arrived.
#[derive(Default)]
struct Turn {
    text: String,
    reasoning: String,
    calls: Vec<Started>,
    results: Vec<ToolResult>,
    /// When its first and last reasoning events were logged, in ms.
    reasoned: Option<(u64, u64)>,
    /// How it was made, when its stream ended and said.
    usage: Option<TurnUsage>,
    /// Whether a person wrapped up its thinking.
    wrapped_up: bool,
}

impl Turn {
    fn is_empty(&self) -> bool {
        self.text.is_empty()
            && self.reasoning.is_empty()
            && self.calls.is_empty()
            && self.results.is_empty()
    }

    /// The assistant row, then a tool row per call in the calls' order: its
    /// result, or [`UNFINISHED_TOOL_CALL`] when none arrived.
    fn into_rows(mut self, conversation_id: i64, rows: &mut Vec<NewMessage>) {
        let assistant = AgentMessage::Assistant {
            content: AssistantContent {
                text: Some(self.text).filter(|t| !t.is_empty()),
                tool_calls: self.calls.iter().map(|c| c.tool_call.clone()).collect(),
                reasoning: None,
            },
        };
        let mut row = to_new_message(&assistant, conversation_id);
        name_calls(&mut row, &self.calls);
        if !self.reasoning.is_empty() {
            set(&mut row, THINKING_KEY, Value::String(self.reasoning));
            if let Some((first, last)) = self.reasoned {
                // Tenths of a second, as the page shows them.
                let tenths = u32::try_from(last.saturating_sub(first) / 100).unwrap_or(u32::MAX);
                let seconds = f64::from(tenths) / 10.0;
                set(&mut row, THINKING_DURATION_KEY, Value::from(seconds));
            }
        }
        if let Some(usage) = self.usage.take() {
            set_made(&mut row, usage);
        }
        if self.wrapped_up {
            set(&mut row, THINKING_WRAPPED_UP_KEY, Value::Bool(true));
        }
        rows.push(row);
        for Started {
            tool_call: call, ..
        } in &self.calls
        {
            let result = match self.results.iter().position(|r| r.tool_call_id == call.id) {
                Some(i) => self.results.remove(i),
                None => ToolResult::text(call.id.clone(), UNFINISHED_TOOL_CALL.to_owned(), false),
            };
            rows.push(tool_row(result, conversation_id));
        }
        for result in self.results {
            rows.push(tool_row(result, conversation_id));
        }
    }
}

/// Write each call's display name and server into its entry in the row's
/// `tool_calls`, in the calls' order; a call to none of the MCP servers has
/// no server.
fn name_calls(row: &mut NewMessage, calls: &[Started]) {
    let entries = row
        .metadata
        .as_mut()
        .and_then(|m| m.get_mut("tool_calls"))
        .and_then(Value::as_array_mut);
    for (entry, call) in entries.into_iter().flatten().zip(calls) {
        let Value::Object(entry) = entry else {
            continue;
        };
        let shown = Value::String(call.display_name.clone());
        entry.insert(CALL_DISPLAY_NAME_KEY.to_owned(), shown);
        if let Some(server) = &call.server {
            entry.insert(CALL_SERVER_KEY.to_owned(), Value::String(server.clone()));
        }
    }
}

/// Write what `usage` has into the row, under [`MADE_KEYS`]; what it lacks
/// is left out.
fn set_made(row: &mut NewMessage, usage: TurnUsage) {
    let k = &MADE_KEYS;
    if let Some(rate) = usage.tokens_per_second() {
        set(row, k.tokens_per_second, Value::from(rate));
    }
    let text = [
        (k.model, usage.model),
        (k.quantization, usage.quantization),
        (k.device, usage.device),
        (k.finish_reason, usage.finish_reason),
    ];
    for (key, value) in text {
        if let Some(value) = value {
            set(row, key, Value::String(value));
        }
    }
    let counts = [
        (k.prompt_tokens, usage.prompt_tokens.map(u64::from)),
        (k.cached_tokens, usage.cached_tokens.map(u64::from)),
        (k.completion_tokens, usage.completion_tokens.map(u64::from)),
        (k.duration_ms, Some(usage.duration_ms)),
        (k.writing_ms, usage.writing_ms),
        (k.context_size, usage.reading.context_size),
        (
            k.trimmed_messages,
            usage.reading.trimmed_messages.map(u64::from),
        ),
    ];
    for (key, value) in counts {
        if let Some(value) = value {
            set(row, key, Value::from(value));
        }
    }
}

/// A result's row: its text as the model read it, and the images it made,
/// by id, which are not sent with it.
fn tool_row(result: ToolResult, conversation_id: i64) -> NewMessage {
    let message = AgentMessage::Tool {
        tool_call_id: result.tool_call_id,
        content: result.content,
        images: result.images.into_iter().map(|image| image.id).collect(),
    };
    to_new_message(&message, conversation_id)
}

/// Give a saved row's metadata the rate of the turn that made it, when the
/// row predates the daemon saving one.
///
/// The rate is its tokens written over its time writing
/// ([`tokens_per_second`]), under [`MADE_KEYS`]. A row that already
/// says its rate, or lacks either figure, is left as it is. The chat history
/// store passes every row it reads through here, so a reply saved before the
/// rate was saved says the same rate it did when the page worked it out.
pub fn fill_made_rate(metadata: &mut Value) {
    let Value::Object(made) = metadata else {
        return;
    };
    let k = &MADE_KEYS;
    if made.contains_key(k.tokens_per_second) {
        return;
    }
    let tokens = made
        .get(k.completion_tokens)
        .and_then(Value::as_u64)
        .and_then(|tokens| u32::try_from(tokens).ok());
    let writing_ms = made.get(k.writing_ms).and_then(Value::as_u64);
    if let Some(rate) = tokens_per_second(tokens, writing_ms) {
        made.insert(k.tokens_per_second.to_owned(), Value::from(rate));
    }
}

/// Set `key` in a row's metadata, making the metadata an object if it had
/// none.
fn set(row: &mut NewMessage, key: &str, value: Value) {
    let mut fields = match row.metadata.take() {
        Some(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    fields.insert(key.to_owned(), value);
    row.metadata = Some(Value::Object(fields));
}

/// The rows a reply's logged `frames` make, for `conversation_id`.
///
/// `finished` is whether the run completed. When it did not, what arrived
/// of the last turn is kept, and the last assistant row is marked
/// [`INCOMPLETE_KEY`]; a reply that produced nothing at all still gets one
/// empty assistant row, marked, so the conversation says the reply stopped.
pub fn rows_from_frames<'a>(
    frames: impl IntoIterator<Item = &'a str>,
    finished: bool,
    conversation_id: i64,
) -> Vec<NewMessage> {
    rows_from_timed_frames(
        frames.into_iter().map(|f| (f, None)),
        finished,
        conversation_id,
    )
}

/// As [`rows_from_frames`], each frame with when it was logged (ms, any
/// origin), so a turn that reasoned records how long for:
/// [`THINKING_DURATION_KEY`], from its first reasoning event to its last.
pub fn rows_from_timed_frames<'a>(
    frames: impl IntoIterator<Item = (&'a str, Option<u64>)>,
    finished: bool,
    conversation_id: i64,
) -> Vec<NewMessage> {
    let mut rows = Vec::new();
    let mut turn = Turn::default();
    for (frame, at) in frames {
        let Ok(event) = serde_json::from_str::<Logged>(frame) else {
            continue;
        };
        match event {
            Logged::TextDelta { content } => turn.text.push_str(&content),
            Logged::ReasoningDelta { content } => {
                turn.reasoning.push_str(&content);
                if let Some(at) = at {
                    turn.reasoned = Some(turn.reasoned.map_or((at, at), |(first, _)| (first, at)));
                }
            }
            Logged::ToolCallStart(started) => turn.calls.push(started),
            Logged::ToolCallComplete { result } => turn.results.push(result),
            Logged::TurnUsage(usage) => turn.usage = Some(usage),
            Logged::ThinkingWrappedUp => turn.wrapped_up = true,
            Logged::IterationComplete {} => {
                std::mem::take(&mut turn).into_rows(conversation_id, &mut rows);
            }
            Logged::FinalAnswer { content } => {
                // The answer as the loop settled it, which the deltas that
                // streamed it may not spell exactly.
                turn.text = content;
                std::mem::take(&mut turn).into_rows(conversation_id, &mut rows);
            }
            Logged::Other => {}
        }
    }
    if !turn.is_empty() {
        turn.into_rows(conversation_id, &mut rows);
    }
    if !finished {
        mark_incomplete(&mut rows, conversation_id);
    }
    rows
}

fn mark_incomplete(rows: &mut Vec<NewMessage>, conversation_id: i64) {
    let last = rows
        .iter()
        .rposition(|row| row.role == crate::domain::chat::MessageRole::Assistant);
    let index = last.unwrap_or_else(|| {
        Turn::default().into_rows(conversation_id, rows);
        rows.len() - 1
    });
    set(&mut rows[index], INCOMPLETE_KEY, Value::Bool(true));
}

#[cfg(test)]
#[path = "replay_tests.rs"]
mod replay_tests;

#[cfg(test)]
#[path = "replay_made_tests.rs"]
mod replay_made_tests;
