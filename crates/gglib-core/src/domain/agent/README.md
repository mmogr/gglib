# agent

<!-- module-docs:start -->

Agent loop domain types.

These types define the core abstractions for the backend agentic loop.
They are pure domain primitives: no LLM backend references, no MCP types,
no infrastructure concerns.

# Modules

| Module | Contents |
|--------|----------|
| [`config`] | [`AgentConfig`] — loop control parameters |
| `limits` | [`TurnLimits`] — a turn's iteration and stagnation limits: what it names (its own limit, or failing that its chat's saved one, which each caller puts there), then the stored settings, then the default; the one resolver the daemon and the CLI share |
| [`tool_types`] | [`ToolDefinition`], [`ToolCall`], [`ToolResult`]: a result's text, which the model reads, and the images the tool stored, as `AttachmentInfo`, which are not sent with it |
| `thinking_line` | [`ThinkingLine`] — the one line a person sees while a model thinks: the opening sentence of its newest paragraph, word for word, at most one new line every four seconds, fed the thinking as it streams with the time as an argument; display only. `AgentEvent::ends_thinking` and `LlmStreamEvent::ends_thinking` — the events that end a stretch of thinking: answer text, or a tool call |
| `tool_call_writing` | [`ToolCallWriting`] — how far the model has got writing a tool call (its tool, and the pieces streamed so far), the `tool_call_writing` event a reply sends while its calls stream |
| `tool_progress` | [`ToolProgressUpdate`] — how far a running tool has got (a [`ToolStage`], steps, place in line), sent to a [`ToolProgressSink`] that never blocks; [`PreviewFrame`] — a small PNG of the image being made, shown and never logged |
| [`messages`] | [`AgentMessage`] — closed conversation-turn enum; a user turn names its images by id, and each is charged [`IMAGE_CHARGE_CHARS`] against the context budget |
| `messages_serde` | Custom `Serialize`/`Deserialize` impls for [`AssistantContent`] |
| [`events`] | [`AgentEvent`] (SSE units, read back from a run's log by a client of the daemon's door), [`LlmStreamEvent`] (stream protocol) |
| `waiting` | [`AgentEvent::waiting_sentence`] — what a wait before a reply says, worded once for every surface and carried on the frame as its `said` (`AgentEvent::model_load_wait`: "Loading Qwen3-4B… 12 s"; `AgentEvent::agent_slot_wait`: "Waiting for a free agent slot, 2 in line… 5 s") |
| [`loop_detection`] | [`LoopDetector`] — repeated tool-call-batch guard (FNV-1a batch signatures) |
| [`stagnation`] | [`StagnationDetector`] — repeated assistant-text guard |
| `transcript` | [`to_new_message`] — an agent message as a saved chat row; [`saved_history`] — a saved chat's prompt and rows as the messages its next turn starts from, the one history every turn is sent, pinned against what the page used to send by `contracts/chats/history.json` |
| `openai_history` | [`parse_openai_messages`] and [`into_agent_messages`] — an `OpenAI` request's `messages` (system, user text and image parts, assistant with `tool_calls`, tool rows) as the loop's history, for a phone-kept chat that runs with builtins; an inline image is named by the id it was stored under, and a refusal names a message by its index, never its text |
| `replay` | [`rows_from_frames`] — a reply's saved rows, rebuilt from its logged events, each turn's [`TurnUsage`] saved under [`MADE_KEYS`], its context's size, the messages trimmed and why it stopped among them; a tool row carries the ids of the images its result lists |
| `turn_usage` | [`TurnUsage`] — how one model turn was made: model, token counts, times, why it stopped; never text. Its writing rate is sent beside the counts it is made from (`tokens_per_second`), and its figure line is said once here (`figure_line`, what `gglib chat` prints after a reply and the GUI under it). [`ContextReading`] — how large the answering server's context was and how many earlier messages did not fit, under one spelling for the proxy's usage frame and the `turn_usage` event |
| [`fnv1a`] | [`fnv1a::fnv1a_64`] — the hash backing both detectors |
| [`tool_display`] | [`tool_display::format_tool_display_name`] and [`tool_display::format_tool_args_summary`] — a tool's name and arguments as the label every surface shows |

# Design Principles

- [`AgentMessage`] is a closed enum so the type system prevents invalid states
  (e.g. a `User` message carrying `tool_calls`).
- [`ToolDefinition`] is a dedicated type — adapter layers convert `McpTool →
  ToolDefinition`; the agent domain must not depend on MCP domain types.
- [`ToolResult`] with `success: false` is **context for the LLM**, not an error;
  tool failures are fed back into the conversation so the model can reason about
  them and retry or adjust its approach.
- [`AgentEvent`] is the unit of SSE emission; every observable state change in
  the loop corresponds to exactly one variant.

<!-- module-docs:end -->
