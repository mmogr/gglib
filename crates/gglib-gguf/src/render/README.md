# render

<!-- module-docs:start -->

A chat rendered through its template the way the pinned llama-server
renders it, so gglib's in-process engine builds the prompt llama-server
would.

[`render_chat`] gives a template exactly what llama-server's Jinja path
gives it at the pin (`common_chat_template_direct_apply_impl`,
`common/chat.cpp:877-951` at llama.cpp b11669): the messages shaped as it
shapes them, the vocabulary's `bos_token` and `eos_token`, `enable_thinking`,
`datetime` and `date_string`, every template kwarg (with llama-server's
launch default `preserve_reasoning: true` and the variables it sets), and
`add_generation_prompt` only when true. No `tools` are given. The
environment behaves as llama's own engine where a chat template can tell:
trimmed and left-stripped blocks, chainable undefined values, a
`strftime_now` on the local clock, `raise_exception`, booleans printed
`True` and `False`, and `tojson` writing what Python's `json.dumps` writes.

`parity_tests.rs` holds every render to what the pinned llama-server's
`POST /apply-template` answered for the same chat, recorded under
`contracts/upstream/llama/bodies/`.

A request's `reasoning_budget_tokens` of 0 renders with thinking off. That
rule is gglib's, not llama-server's (which ends thinking at its sampler),
and it lives in [`ChatKwargs::from_request`]. Which budget is 0 is read by
`gglib_core::request_pipeline::budget_turns_thinking_off`, whose stage sends
llama-server `enable_thinking: false` for the same requests, so both engines
render them with thinking off.

A request's `reasoning_effort: "none"` turns thinking off, and is handed to
the template as its `reasoning_effort` only when the template lists `none`
among its levels, as llama-server hands it on
(`tools/server/server-common.cpp:1646-1653` at b12774): some templates
raise on it. [`ChatTemplate::reasoning_effort_levels`] works the list out as
llama-server's `chat_template_caps.reasoning_effort_levels` is worked out
(`common/jinja/caps.cpp:596-655` at b12774): the template renders one user
turn at each of seven levels and at one it cannot know, a level that raises
or renders as the unknown one is out, and levels that render alike are one
level under the highest name. `effort_tests.rs` holds the list and the
render to what the pinned llama-server answered for Inkling 2's template.

Deliberately left out, because each rests on llama's own analysis of which
inputs a template reads: a system message merged into the next turn for a
template with no system role (`common/chat.cpp:1339-1341`), text turned
into typed content parts for a template that reads only those
(`common/chat.cpp:507-518`), and the default `enable_thinking` for a
template whose flag changes something other than a reasoning block (see
[`ChatKwargs`]). Messages are text. A mapping built in a template keeps its
order, but one inside a kwarg reaches the template with its keys sorted,
where llama-server keeps the request's order.

Also left out: the GGUF's `tokenizer.chat_template.tool_use`, which
llama-server renders in place of `ChatML` when the default template is
empty or `chatml` (`common/chat.cpp:744-758`), and the marking of a
message's text as user input, by which llama-server leaves a leading BOS
or trailing EOS in place when a message's own text supplies it
(`common/chat.cpp:938-949`). Here the tokenizer's BOS or EOS is dropped
wherever it comes from.

# Structure

- `mod.rs` - `render_chat`, `ChatTemplate` (the source llama-server serves,
  with its `ChatML` fallback and two upstream patches), `VocabTokens`,
  `ChatMessage`, `RenderError`, and the variables in llama-server's order
- `kwargs.rs` - `ChatKwargs`: a request's `chat_template_kwargs`,
  `reasoning_effort`, and the zero-budget rule; and the rule a template's
  effort levels are worked out by
- `messages.rs` - each message as llama-server shapes it for a template
- `env.rs` - the minijinja environment and `strftime_now`
- `tojson.rs` - `tojson` as Python's `json.dumps`
- `tests.rs` - the inputs, one at a time
- `effort_tests.rs` - a template's effort levels, and `"none"` handed on
  or left out
- `parity_tests.rs` - the recorded renders, byte for byte
- `testdata/` - the three dateless templates the recorder renders, at the
  pin, and Inkling 2's

<!-- module-docs:end -->
