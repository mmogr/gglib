# gglib-proxy

<!-- crate-header:start -->
![Tests](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-proxy-tests.json) ![Coverage](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-proxy-coverage.json) ![LOC](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-proxy-loc.json) ![Complexity](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-proxy-complexity.json)

Layer: **infrastructure** · [workspace diagram](../README.md#architecture-overview)
<!-- crate-header:end -->

**OpenAI-compatible proxy** — the front door to your local models, with an integrated MCP Streamable HTTP gateway.

Everything between the `OpenAI` request and llama-server happens here: a
drift alarm that logs, counts, and flags any tool-call markup llama-server
left in client-visible output, context defense, sampling authority, and
admission. This is the crate that makes a local model behave
like an API provider.

## Architecture

This crate is in the **Infrastructure Layer** — it provides external API compatibility by bridging `OpenAI` clients to internal llama-server instances.

## Overview

This crate provides an OpenAI-compatible HTTP server that:

1. **Receives requests** in `OpenAI` API format (`/v1/chat/completions`, `/v1/embeddings`, `/v1/models`)
2. **Routes to llama-server** instances managed by gglib-runtime
3. **Streams responses** back to clients with proper SSE formatting
4. **Exposes MCP tools** via [MCP Streamable HTTP](https://modelcontextprotocol.io/specification/2025-03-26/basic/transports#streamable-http) at `/mcp`
5. **Truncates oversized history** to protect local model context windows (see [History Truncation](#history-truncation))
6. **Acts on conversations that repeat the exact same call** — it forwards them with a note telling the model what it has repeated, and ends the run if the model repeats again after that (see [Loop & Stagnation Defence](#loop--stagnation-defence))
7. **Exposes a live proxy dashboard** — active connections, per-slot context usage, recent request history, and prompt-cache health and reuse — via `GET /v1/gglib/proxy/status` (JSON) and `GET /v1/gglib/proxy/status/stream` (SSE), consumed by both the CLI (`gglib proxy dashboard`) and the GUI's Endpoint place and Diagnostics › Live (see [Proxy Dashboard](#proxy-dashboard))

## Internal Structure

```text
┌─────────────┐     ┌─────────────┐     ┌──────────────────┐
│ OpenAI SDK  │────▶│ gglib-proxy │────▶│ llama-server     │
│ or Client   │◀────│ (this crate)│◀────│ (via runtime)    │
└─────────────┘     └──────┬──────┘     └──────────────────┘
                           │
                    POST /mcp (JSON-RPC)
                           │
               ┌───────────▼────────────┐
               │   MCP servers (via     │
               │   gglib-mcp service)   │
               └────────────────────────┘
```

### Key Design Decisions

- **No runtime or database below it**: its gglib dependencies are `gglib-core`, `gglib-mcp`, `gglib-broadcast` and `gglib-build-info`; it takes neither sqlx nor gglib-runtime, whose implementations its caller injects through `gglib-core`'s ports
- **No host probe**: the machine's name and free disk come from the `HostFacts` readers its caller passes in `ServeConfig`, never from sysinfo, so the crate builds for iOS
- **Bind externally**: `serve()` takes a pre-bound `TcpListener` from supervisor
- **Router, not validator**: Inbound `/v1/chat/completions` requests are parsed into a narrow `ChatRoutingEnvelope` (just `model`, `stream`, `num_ctx`) and then forwarded as raw bytes. Unknown fields and `OpenAI` content variants (array-form `content`, bare-string `stop`, future extensions) pass through as they came, except where a request-pipeline stage rewrites message text in either shape. Schema validation is llama-server's responsibility.
- **Domain → API mapping**: `OpenAI` types live here, domain types in gglib-core

## Module Architecture

```text
┌──────────────────────────────────────────────────────────────────────────────────────┐
│                                 gglib-proxy                                          │
├──────────────────────────────────────────────────────────────────────────────────────┤
│                                                                                      │
│  ┌─────────────┐  builds  ┌─────────────┐  guards  ┌─────────────┐  ┌─────────────┐  │
│  │  server.rs  │─────────▶│  router.rs  │◀─────────│   access/   │  │   lib.rs    │  │
│  │  AppState,  │          │ routes and  │          │   remote/   │  │ Entry point │  │
│  │   serve()   │          │ layer order │          │   chats/    │  │             │  │
│  └─────────────┘          └──────┬──────┘          └─────────────┘  └─────────────┘  │
│                                  │                                                   │
│                                  │ each path to its handler                          │
│                                  ▼                                                   │
│  ┌──────────────────────────────────────────────────────────────────────────────┐    │
│  │ /v1/chat/completions            server.rs ─▶ forward.rs                      │    │
│  │ /v1/chat/completions/control    control.rs                                   │    │
│  │ /v1/embeddings                  embeddings.rs                                │    │
│  │ /v1/models(/{name})             models_endpoint.rs                           │    │
│  │ /v1/gglib/models/{name}/detail  model_detail_endpoint.rs                     │    │
│  │ /v1/gglib/models/{name}/load    load_endpoint.rs                             │    │
│  │ /v1/gglib/titles                titles.rs ─▶ server.rs                       │    │
│  │ /v1/images/generations          images.rs                                    │    │
│  │ /v1/gglib/images/drawing        images.rs                                    │    │
│  │ /v1/gglib/proxy/status(/stream) server.rs, reading dashboard.rs              │    │
│  │ /v1/gglib/proxy/cache/clear     admin.rs                                     │    │
│  │ /v1/gglib/proxy/shutdown        admin.rs                                     │    │
│  │ /v1/gglib/runs/*                runs/                                        │    │
│  │ /v1/gglib/chats/*               chats/                                       │    │
│  │ /v1/gglib/attachments/*         chats/                                       │    │
│  │ /mcp                            mcp/                                         │    │
│  └──────────────────────────────────────────────────────────────────────────────┘    │
│                                                                                      │
│  ┌─────────────────────────────────────────────┐                                     │
│  │  mcp/                                       │                                     │
│  │  ├─ handlers.rs   (POST/GET/DELETE /mcp)    │                                     │
│  │  ├─ meta_tools.rs (the three meta-tools)    │                                     │
│  │  ├─ types.rs      (JSON-RPC & MCP types)    │                                     │
│  │  └─ session.rs    (Mcp-Session-Id tracking) │                                     │
│  └─────────────────────────────────────────────┘                                     │
│                                                                                      │
│  ┌─────────────────────────────────────────────┐                                     │
│  │  dashboard.rs                               │                                     │
│  │  aggregates connections.rs (active reqs),   │                                     │
│  │  slots.rs / slots_poller.rs (context usage),│                                     │
│  │  metrics.rs (recent requests) into one      │                                     │
│  │  DashboardSnapshot (JSON or SSE)            │                                     │
│  └─────────────────────────────────────────────┘                                     │
│                                                                                      │
└──────────────────────────────────────────────────────────────────────────────────────┘
```

**Module Descriptions:**
- **`server.rs`** — The composition root: `AppState`, and `serve()`, which builds the state and the router; also the `/health`, `/v1/chat/completions`, `/v1/gglib/proxy/status`, and `/v1/gglib/proxy/status/stream` handlers
- **`router.rs`** — Which routes exist, and which guards wrap which, in what order (see the [`access`](src/access/) module)
- **`tunnel_routes.rs`** — `TUNNEL_REACHABLE`, every route a paired machine reaches through the tunnel; test builds only, held to `router.rs` by `router_tests.rs`
- **`refusal.rs`** — The error envelope's shared writer, and the answers no handler writes: an unknown path, a wrong method, a request an extractor could not read
- **`admin.rs`** — `POST /v1/gglib/proxy/cache/clear` and `POST /v1/gglib/proxy/shutdown`: clearing the caches, and stopping the daemon
- **`observers.rs`** — `ProxyObservers`: what a proxy run reports to that outlives the run, owned by the supervisor so a restarted proxy keeps counting into the same place
- **`serve_config.rs`** — `ServeConfig`: everything `serve()` is started with, one named field each
- **`host_facts.rs`** — `HostFacts`: the readers a caller hands in for this machine's name and the free space on a disk, each optional; `HostFacts::none()` has neither
- **`models.rs`** — OpenAI-compatible request, response and error types, and the error response factories
- **`models_endpoint.rs`** — `GET /v1/models`: each model's advertised context window, which has to describe what a launch would serve, less a safety margin; and `GET /v1/models/{name}`, one entry of that list
- **`models_list.rs`** — The `/v1/models` list (`ModelsResponse`, `ModelInfo`), built from the catalogue's summaries; it serializes and deserializes, for a reader of the list on another machine
- **`models_gglib.rs`** — `GglibInfo`, the list's `gglib` object: this build's version and the features (`Feature`) this process serves, which `models_endpoint.rs` reads off the ports it was handed
- **`profiles.rs`** — Which `{model}:{profile}` variants `/v1/models` lists
- **`model_detail_endpoint.rs`** — `GET /v1/gglib/models/{name}/detail`: one model in full, resolved as a chat request would resolve it, without its file path or port
- **`load_endpoint.rs`** — `POST /v1/gglib/models/{name}/load`: admits a model as a chat completion would and drops the lease at once, so the model is resident before a turn needs it; answers a `LoadResponse`
- **`forward.rs`** — HTTP forwarding to llama-server: the request shaped by core's `request_pipeline::apply`, and the streamed reply forwarded frame for frame, its tool calls held for repair
- **`frame_edit.rs`** — The only edits a forwarded frame takes: `model` named as served, the usage reading for a client that asked, an error frame's `code` as a string, and a finish frame's tool calls dropped once a repair has replaced them
- **`forward_unary.rs`** — The non-streaming half of `/v1/chat/completions`: one request up, one body back, normalised, judged by `repair` and answered with the draw that validates
- **`unary_body.rs`** — A non-streaming request sent and its body read whole within the total bound, and scanned by the drift alarm; shared by the chat and embeddings routes
- **`control.rs`** — `POST /v1/chat/completions/control`: a press that ends a live reply's thinking, handed to the llama-server running the model it names, found among the running servers and never admitted or loaded; llama-server's answer comes back unchanged, and where there is no server to hand it to it is refused in fixed words
- **`titles.rs`** — `POST /v1/gglib/titles`: a chat's title, asked for with core's `domain::title` as a chat completion of the proxy's own, which `server.rs` answers as it answers a client's
- **`embeddings.rs`** — `POST /v1/embeddings`; the chat path minus truncation, sampling, sessions and SSE, plus the pre-swap guard that keeps a non-embedding model from being loaded to serve it
- **`images.rs`** — `POST /v1/images/generations`, `OpenAI`'s Images API over the daemon's image driver; its handler body is public because the daemon mounts it at `POST /api/images/generations` too, and is told which door it answers (`Reader`): a draw the image runtime failed carries the runtime's own words at the daemon's door and only the kind of failure at this one, as the words can name a file by its path. `GET /v1/gglib/images/drawing` answers whether a turn sent with Draw pressed can draw here, lists this machine's image models, and judges the one `?image_model=<id>` chooses, by core's `drawing_availability`
- **`images_stream.rs`** — The streamed form: `image_generation.progress` at every stage and step, `image_generation.partial_image` at most `partial_images` times, evenly spread, and one `image_generation.completed` per image, last; a failure partway is an `error` event
- **`image_refusal.rs`** — The pre-swap refusal of a chat completion that carries an image for a model with no projector (`model_cannot_read_images`); the rule and the words are `gglib_core::request_pipeline`'s — see [Images](#images)
- **`body_limit.rs`** — The 32 MiB body limit of `POST /v1/chat/completions` and `PUT /v1/gglib/runs/{id}`, and the coded 413 (`request_too_large`) a larger body gets
- **`token_calibration.rs`** — Per-model chars-per-token estimator (EWMA over real `usage.prompt_tokens`) that sizes the truncation budget; a request that carried an image teaches it nothing
- **`upstream_health.rs`** — Consecutive-failure watchdog that recycles a degraded (empty-response / first-byte-timeout / stalled) llama-server; feeds `DashboardSnapshot.upstream_health`
- **`loopback.rs`** — The one builder of an HTTP client for a server on this machine: `no_proxy()` applied, so a request to `127.0.0.1` never goes through `HTTP_PROXY` or the system proxy (#1085); used by this crate's upstream client and by every other crate that talks to the daemon or llama-server
- **`metrics.rs`** — `ContextMetricsStore` ring buffer feeding `DashboardSnapshot.recent_requests`
- **`generation.rs`** — What one turn generated (completion tokens, reasoning characters, tool calls queued for the client, finish reason, time between the first and last generated token the upstream streamed): metered as a streamed turn drains, read from the body of one that is not, and written onto the turn's `recent_requests` entry once it is over
- **`repair.rs`** — Tool-call repair: validates emitted `tool_calls` against the advertised schema and, when they do not conform, re-issues the turn: with `tool_choice: "required"`, so llama.cpp's own schema-derived grammar does the correcting. gglib originates no grammar of its own here — see [Tool-call repair](../../docs/tool-call-repair.md) and [ADR 0002](../../docs/adr/0002-defer-tool-call-constraint-to-llama-cpp.md)
- **`connections.rs`** — `ActiveConnectionsRegistry` + RAII `ConnectionGuard`; tracks every in-flight `/v1/chat/completions` request through `Queued` → `ProcessingPrompt` → `Generating`, feeding `DashboardSnapshot.active_connections`
- **`slots.rs`** — Fetch + defensive parsing of llama.cpp's native `GET /slots` endpoint into `SlotSnapshot`; also provides slot I/O primitives (`save_slot`, `restore_slot`, `clear_slot_files`, `sanitize_session_id`)
- **`slot_eviction.rs`** — Disk-aware byte-budget LRU eviction of the slot files, over core's pure selection, and the reaping of orphaned `.tmp` files
- **`canonicalization.rs`** — System prompt stabilization (the IDE's dynamic date/time/line-count lines are coarsened in place so the prompt stops changing between requests) and `tools[]` order canonicalization, both for cache-prefix stability
- **`fallback_session.rs`** — The session id of a request that names none: a hash of its system prompt and its first user message, that message's images included
- **`cache_lifecycle.rs`** — KV cache save→forward→save orchestration with semaphore gating and retry logic
- **`slot_cache_state.rs`** — `SlotCacheState`, the one value holding what is remembered of the slot cache between requests: the session held in RAM, what was cleared, and when the running llama-server started; a clear and a restart each change it through one method
- **`sse_stream.rs`** — SSE stream extraction helper for separating chat completion responses from Server-Sent Events
- **`usage_reading.rs`** — What a streamed reply's usage frame also says of its context (the answering server's launched context and how many messages were shortened to fit), and that only a client whose own body set `return_progress` is told (see [The context reading](#the-context-reading))
- **`client_send.rs`** — Each send of a streamed reply to its client waits at most the send bound, so a client that stopped reading is let go (see [When the upstream stops talking](#when-the-upstream-stops-talking))
- **`upstream_read.rs`** — llama-server's streamed reply read into frames (each with its JSON and events) and comments for the drain, under the idle bound, and the `upstream_timeout` bodies a streaming client is sent when the upstream goes quiet before its reply or partway through it (see [When the upstream stops talking](#when-the-upstream-stops-talking))
- **`slots_poller.rs`** — Background task that polls `slots.rs` on an interval with exponential backoff, caching the latest `SlotsPollResult`
- **`dashboard.rs`** — `DashboardSnapshot`, the unified data contract aggregating `connections.rs` + `slots_poller.rs` + `metrics.rs`; `spawn_dashboard_publisher` recomputes and broadcasts it once per second for `/v1/gglib/proxy/status/stream` subscribers
- **`sampling_audit.rs`** — Whether the sampling gglib resolved reached llama-server intact, compared against what a slot reports for the request; feeds `DashboardSnapshot.sampling_audit`
- **`audit_records.rs`** — The two records the sampling readback keeps because nothing on the wire confirms them: the reasoning controls gglib decided, and the names of the client fields the trust gate dropped
- **`props.rs`** — llama-server's `GET /props` read: the sampler table a request falls back to when gglib names nothing
- **`template_caps_read.rs`** — The template-capability half of a `GET /props` read, kept apart from the sampler table so one missing half does not discard the other
- **`access/`** — The Host, origin and bearer guards and the CORS layer; the daemon installs the Host and origin guards and the CORS layer in its own router too
- **`remote/`** — The proxy's side of the remote tunnel: `remote_marker` reads the tunnel's markers, `device_gate` refuses a tunnelled request no device token admitted, `mcp_tunnel_guard` refuses every tunnelled `/mcp` request, and the MCP servers a paired device's run is offered
- **`chats/`** — `/v1/gglib/chats` and `/v1/gglib/chats/{id}`: a paired device lists and opens the hub's chats, each with what the hub says of its branches, and changes one at `/v1/gglib/chats/{id}/changes` as the hub's page does (ADR 0017), and keeps a picture it had drawn again beside the one a tool drew at `/v1/gglib/chats/{id}/pictures` (ADR 0018); `POST /v1/gglib/attachments` and `GET /v1/gglib/attachments/{id}`: it stores an image a turn will name by id, and reads one back; any request not tunnelled from a named device is refused `device_not_named`
- **`runs/`** — `/v1/gglib/runs/*`: a paired device starts, reads and cancels its own runs through the tunnel, adds a turn to a hub chat with `?kind=agent`, and runs a chat it keeps itself through the agent loop with `?kind=chat&tools=3,7`, the ids of the open servers it may use, or `?kind=chat&tools=none` with none (and `&draw=true` to draw); the SSE framing is shared with the daemon's `/api/runs`
- **`mcp/`** — MCP Streamable HTTP gateway (see [below](#mcp-streamable-http-gateway))
  - **`mcp/handlers.rs`** — `POST /mcp` JSON-RPC dispatch, `GET /mcp` (405), `DELETE /mcp` (terminate session)
  - **`mcp/meta_tools.rs`** — The three meta-tools `tools/list` returns (`search_tools`, `get_tool_schema`, `invoke_tool`), over an index of every running server's tools
  - **`mcp/types.rs`** — JSON-RPC 2.0 and MCP protocol wire types
  - **`mcp/call_result.rs`** — an MCP server's tool result passed on as MCP content items: text as text, images inline with their `mimeType`
  - **`mcp/session.rs`** — `Mcp-Session-Id` tracking and validation
  - **`mcp/drawing.rs`** — `builtin__generate_image`, gglib's own drawing tool: offered only with the `mcp_drawing` setting on and something to draw with; answers the image inline, with `notifications/progress` for a caller that sent a token
- **`lib.rs`** — Public API and module re-exports

## KV Cache Session Persistence

When enabled via `--cache` and `--slot-dir`, the proxy saves per-session KV cache
state to disk between requests, enabling sequential multi-agent workflows to
resume from prior context without re-computation.

- **Flat on-disk layout:** slot files are stored directly under `--slot-dir` as
  `{model_id}__{session_id}.bin` (no per-session subdirectories — llama-server's
  save/restore endpoint rejects filenames containing a path separator).
- **Atomic saves:** a save asks llama-server to write to a per-attempt temp name
  (`{model_id}__{session_id}.{nonce}.tmp`) and only renames it onto the final
  `.bin` name after a confirmed-complete write. Restore/eviction only ever see
  `*.bin`, so a save that times out or is retried mid-write can never produce a
  torn or partially-written file at the name anything else reads. Save/restore
  use generous timeouts (120s/60s) matching multi-GB slot files.
- **Semaphore gating:** A `Semaphore(1)` ensures only one save→forward→save cycle
  runs at a time (single-slot llama-server constraint).
- **Fail-open mtime guard:** If a cached slot file predates the current
  llama-server process's start time (indicating a stale cache from a prior
  server instance), restore is skipped. The start is recorded wherever an
  admission reports a freshly started server: a chat completion's first
  attempt, its retry after it found the upstream dead, and
  `POST /v1/gglib/models/{name}/load` (not for an image model on `sd-server`,
  which has no slots; its load answers context 0).
- **Partial-KV models bypass the layer entirely:** sliding-window, hybrid, and
  recurrent/SSM architectures keep only part of the token history in KV memory.
  llama-server's slot files omit the context checkpoints those models need to
  resume, so a restore re-prefills the whole prompt — and, by pre-filling the
  slot, stops llama-server from consulting its host-RAM prompt cache, which
  *does* carry checkpoints and would have resumed cheaply. The proxy therefore
  makes no save or restore calls for these models and leaves conversation
  switching to the RAM cache. Detected from GGUF metadata by
  `gglib_core::domain::kv_memory_is_partial`, resolved per launch by
  `gglib_runtime::llama::args::resolve_slot_restore` (which logs its reasoning),
  and overridable with `GGLIB_FORCE_HYBRID_DISK_CACHE=1`.
- **Disk-aware byte-budget eviction:** a background sweep evicts the
  least-recently-used `.bin` files once the cache exceeds a byte budget — by
  default a quarter of (free disk space + the cache's own footprint),
  recomputed on every sweep; override with `--cache-disk-gb` or
  `GGLIB_CACHE_DISK_GB`. The free space is what `ServeConfig.host`'s
  free-disk reader reads; a reader that cannot tell counts as none, so the
  budget is a quarter of the cache's own footprint, and with no reader there
  is no default budget and no slot file is evicted. The same sweep also reaps
  orphaned `.tmp` files left behind by an interrupted save.
- **Clear endpoint:** `POST /v1/gglib/proxy/cache/clear` (with optional `X-Gglib-Session-Id`
  header) clears cached slot files for a session or all sessions.

CLI usage:
```bash
gglib proxy --cache --slot-dir ~/.cache/gglib/slots --cache-disk-gb 100
gglib proxy cache-clear --host 127.0.0.1 --port 8080 --session-id my-session
```

## API

### Endpoints

"Auth" is whether the endpoint requires `Authorization: Bearer <key>` *when a
key is configured*. With no key configured — the loopback default — nothing on
this table requires one. The Host allowlist applies to every row regardless,
including `/health`. A `POST` or `DELETE` whose `Origin` is neither a local
page nor the proxy's own is refused with `403 origin_not_allowed`: one from a
page on another site, and one from a browser extension (`chrome-extension://`,
`moz-extension://`), which no setting admits. A program, which sends no
`Origin`, is not affected. See the [`access`](src/access/) module.

"Named device" rows refuse any request not tunnelled from a named device
with `403 device_not_named`.

| Endpoint | Method | Auth | Description |
|----------|--------|------|-------------|
| `/health` | GET | open | Health check (always 200, `{"status":"ok"}` and nothing else) |
| `/v1/models` | GET | bearer | List available models, each with its catalog id, and this machine's name — see [The model list](#the-model-list) |
| `/v1/models/{name}` | GET | bearer | The entry `/v1/models` lists with that `id`, exactly as listed; any other id is `404 model_not_found` |
| `/v1/gglib/models/{name}/detail` | GET | bearer | One model in full, by id, name or `name:profile` — see [The model list](#the-model-list) |
| `/v1/gglib/models/{name}/load` | POST | bearer | Have a model resident before a turn needs it, admitted as a chat completion would be; optional `num_ctx` in the body; answers `{model, started, context}` |
| `/v1/chat/completions` | POST | bearer | Chat completion (streaming/non-streaming) |
| `/v1/gglib/titles` | POST | bearer | A title for the chat its first questions start: `{model, questions}` answered `{title}`, null when there is too little to name or the model gave none |
| `/v1/embeddings` | POST | bearer | Embeddings — see [Embeddings](#embeddings) |
| `/v1/images/generations` | POST | bearer | Draw with the daemon's image driver, `OpenAI`'s Images API; `stream: true` for progress, partial images and one completed event per image; gglib's `image`, `mask` and `strength` draw from a picture, all of it or where the mask is white |
| `/v1/gglib/images/drawing` | GET | bearer | Whether a turn sent with Draw pressed can draw here, and the image models to choose from: `{available, code?, reason?, model?, model_id?, models}`; `?image_model=<id>` judges that one |
| `/mcp` | POST | bearer | MCP Streamable HTTP — JSON-RPC dispatch |
| `/mcp` | GET | bearer | Returns 405 (server-push not yet supported) |
| `/mcp` | DELETE | bearer | Terminate MCP session by `Mcp-Session-Id` |
| `/v1/gglib/proxy/status` | GET | bearer | Proxy dashboard snapshot (JSON) — see [Proxy Dashboard](#proxy-dashboard) |
| `/v1/gglib/proxy/status/stream` | GET | bearer | Proxy dashboard live updates (SSE, hydrate-then-stream) |
| `/v1/gglib/proxy/cache/clear` | POST | bearer | Clear KV cache for a session or all sessions (optional `X-Gglib-Session-Id` header) |
| `/v1/gglib/proxy/shutdown` | POST | bearer | Stop the whole daemon; the body must be `{"confirm":"shutdown"}` |
| `/v1/gglib/runs` | GET | bearer | The runs the caller may see, newest first; a paired device sees only its own |
| `/v1/gglib/runs/{id}` | PUT | bearer | Start a run with the body as its request, or answer with the caller's run that has the id (201 new, 200 existing); `?kind=agent` and `?kind=chat&tools=…` as in [`runs/`](src/runs/) |
| `/v1/gglib/runs/{id}` | GET | bearer | One run |
| `/v1/gglib/runs/{id}/events` | GET | bearer | A run's events (SSE), from `?after=N` |
| `/v1/gglib/runs/{id}/cancel` | POST | bearer | Cancel a run; idempotent |
| `/v1/gglib/chats` | GET | bearer + named device | The hub's chats, newest first |
| `/v1/gglib/chats/{id}` | GET | bearer + named device | One chat and its rows |
| `/v1/gglib/chats/{id}/changes` | POST | bearer + named device | An edit, a regenerate or a branch of one chat (ADR 0017) |
| `/v1/gglib/chats/{id}/pictures` | POST | bearer + named device | Keep a picture beside the one it was made from (ADR 0018) |
| `/v1/gglib/attachments` | POST | bearer + named device | Store an image, the raw body (at most 8 MiB), and answer its id, type, size and estimated prompt tokens |
| `/v1/gglib/attachments/{id}` | GET | bearer + named device | A stored image's bytes, as they were sent |

### Model Resolution

The `model` field in requests supports:
- Exact model name: `"llama-3.2-3b-q4_k_m"`
- Model ID: `"1"` (database ID)

### The model list

Each `/v1/models` entry's `id` is what a client sends back as `model`: the
model's name, or `{name}:{profile}` for a listed profile variant. Two
quantizations of one model share its name, so a name another model has is
listed with a suffix: `{name}@{quantization}` (`qwen3@Q6_K`), or, when two
models of that name share the quantization too or have none recorded,
`{name}@{gglib_id}` (`qwen3@7`). Every route that takes a model accepts
both forms, a route that takes a `:{profile}` suffix takes it after them,
and a bare shared name still means the one with the lowest `gglib_id`.
Beside it, gglib adds:

- `gglib_id` — the model's id in this machine's catalog, which is never
  reused. A variant carries its base model's. It means something only on
  this machine; `id` is what a client sends.
- `profile` — on a variant, the profile it selects; absent on a base entry.
- `quantization` — the model's quantization (`Q4_K_M`), the one its
  `description` names; absent when the catalog recorded none. A variant
  carries its base model's.
- `capabilities` — what the model does beyond text chat, in this order:
  `"embeddings"` (tagged `embedding`), `"vision"` (linked to a projector),
  `"image_generation"` (its weights name an image family: a model that draws,
  which is refused for chat and has no `context_window`) and `"reasoning"`
  (tagged `reasoning`: a model that thinks, which a client reads to offer a
  Thinking switch). Absent, never `[]`, on a model that is none of them; a
  variant carries its base model's.

The list also carries `machine_name`, this machine's host name cut to its
first label and kept only when that is 1 to 63 ASCII letters, digits, `-` or
`_` (`gglib_core::domain::machine_name`). It is read on every request, from
the reader `ServeConfig.host` carries, and it is absent when there is no
reader or the host name is unreadable or is not a plain label. `/health`
never carries it: it answers without credentials.

`GET /v1/models/{name}` is `OpenAI`'s read of one model: the entry the list
holds under that `id`, picked from the same list, so the two never disagree.
Only a listed `id` is answered (a `/` in it sent as `%2F`); anything else,
a catalogue id or an unlisted profile included, is `404 model_not_found`.

`GET /v1/gglib/models/{name}/detail` answers one model as a `ModelLookup`:
`detail` is the `ModelDetailDto` the inspector reads, without `filePath` or
`port`, with `isServing` true when the model is resident in either slot; and
`profile` is the profile the identifier named. `{name}` is resolved as a chat
request's `model` is — id first, then exact name, then a `name@…` id, then
a `:profile` suffix — and a name containing `/` is sent percent-encoded
(`org%2Fqwen`). Unknown is `404 model_not_found`; so is any model but the
pin on a pinned endpoint, whatever suffix it carries, as `/v1/models` does
not list it either. A suffix
that names no configured profile is `404 profile_not_found`, on a model the
endpoint answers for. It sits behind the same bearer and device gate as
`/v1/models`.

### Context Size

Pass `num_ctx` at the request root to override default context size:

```json
{
  "model": "llama-3.2-3b-q4_k_m",
  "num_ctx": 8192,
  "messages": [...]
}
```

### Model Capability Auto-Detection

When the proxy auto-starts a llama-server for an incoming request, it reads the
model's capability tags and automatically enables the appropriate llama-server
flags — no extra configuration required:

| Tag | Effect |
|-----|--------|
| `"mtp"` | Enables MTP speculative decoding (`--spec-type draft-mtp --spec-draft-n-max 2 --spec-draft-p-min 0.75`) |
| `"reasoning"` | Enables reasoning format extraction (`--reasoning-format deepseek` or equivalent) |
| `"agent"` | Enables Jinja template support (`--jinja`) |
| `"embedding"` | Enables embedding mode (`--embeddings`) — see [Embeddings](#embeddings) |

Tags are detected automatically at model import time from GGUF metadata and
stored in the model catalog. This parity is architecturally enforced: the proxy,
GUI, and CLI all route through the single translator `build_server_config` in
`gglib-runtime`, so any model that works correctly when started from the GUI
or CLI will behave identically when auto-started by the proxy.

`gglib serve <model>` is this same stack pinned to one model: it refuses
requests for any other model rather than swapping, which gives clients that
cannot switch via `/v1/models` a fixed endpoint without giving up the
dashboard, cache lifecycle or request normalization. It takes the same cache
flags (`--cache`, `--slot-dir`, `--cache-disk-gb`) as `gglib proxy`,
opt-in on both.

A request names its model by catalog id or by name. The proxy resolves it
once, before the loop guard or admission, and everything after keys on the
model it found: admission is by its id, and the connection, the loop guard's
log, the per-model counters and the streamed `model` echo carry its name. So
`3` and `qwen` are one model everywhere, and the pin compares ids — the pinned
model answers to both, and a model the catalog does not hold is
`model_not_found`, pinned or not. A bare name costs two catalog reads: that
one and admission's launch lookup.

In pinned mode `GET /v1/models` advertises only the pinned model, matched by
id, so a client is never offered a model the endpoint would refuse. Its
`{model}:{profile}` variants remain listed: a profile changes only the request
body, never which model actually runs, so it never reaches the pinned guard.

### Embeddings

`POST /v1/embeddings` routes through the same `ModelRuntimePort::admit` path as
chat completions, so admission control, model swap, launch narration and the
dashboard all apply unchanged. It is also the endpoint that benefits most from
the second resident slot: an embedding model small enough to co-reside is
admitted without displacing the chat model at all.  `input` accepts both `OpenAI` shapes — a bare string and an
array of strings — along with `encoding_format` and anything llama-server
grows later, because the proxy reads only `model` out of the body and forwards
the rest as raw bytes.

Which models can serve it is advertised by `/v1/models`: an embedding model's
entry carries `"capabilities": ["embeddings"]`.  A plain chat model's entry is
unchanged — the field is omitted entirely rather than sent as an empty array —
and one that reads images lists `"vision"` there (see [Images](#images)), and
one tagged `reasoning` lists `"reasoning"` after it.

#### Embedding mode is exclusive, and that has a cost

llama-server reads `--embeddings` as *restrict to only the embedding use
case*.  A server started with it **refuses chat completions**; a server
started without it answers `/v1/embeddings` with a 501.  The mode is therefore
a property of the launch, not of the request, and gglib decides it from the
model's `"embedding"` tag — detected at import time from the GGUF's
`{arch}.pooling_type` or an encoder-only `general.architecture`, and
re-derivable at any point with `gglib model retag`.  The launch and the
endpoints here read the tag through one predicate,
`capability_tags::is_embedding`, which ignores case: a model hand-tagged
`Embedding` is an embedding model to all of them.

Two consequences follow, both deliberate:

- **An embeddings request for a model that is not loaded may cost a swap**,
  and the server it leaves running cannot serve chat until something swaps
  back.  A workload interleaving retrieval and generation used to thrash on
  this — a swap per request.  Admission control removes the thrash from both
  ends: requests for the same model are batched so one swap serves a burst,
  and an embedding model small enough to co-reside takes a second VRAM slot and
  stops swapping altogether.  See
  [admission](../gglib-runtime/src/process/admission/README.md).
- **Neither endpoint will admit a model it cannot use.**  An embeddings
  request naming a model without the tag is refused with 400
  (`not_an_embedding_model`), and a chat completion naming a tagged model is
  refused with 400 (`embedding_model_cannot_chat`) — both *before* `admit` is
  called.  Forwarding either would spend a VRAM slot starting a server that
  could only reply 501. A chat completion naming an image model is refused
  the same way, with 400 (`image_model_cannot_chat`), before the image check
  and before `admit`. Admitting an image model launches it on `sd-server`,
  so every other door that admits for chat refuses it first by the same
  code (core's `refuse_unless_chats`).

If a genuine embedding model is missing the tag, `gglib model retag <id>`
re-derives it from the persisted GGUF metadata without re-reading the file.

### Images

A message may carry images as `image_url` parts, and the proxy forwards them
to llama-server as the client sent them. Three things are the proxy's own:

- **Which models read them.** A model linked to a projector
  (`gglib model update <model> --projector <path>`) is launched with
  `--mmproj`, and its `/v1/models` entry carries `"capabilities": ["vision"]`.
- **A refusal by name.** A chat completion with an image anywhere in its
  messages, history included, for a model with no projector is refused with
  400 (`model_cannot_read_images`) *before* `admit` is called, beside the
  embedding refusal and for the same reason: forwarded, it would load the
  model, evicting whatever was serving, to collect llama-server's HTTP 500
  "image input is not supported". The message names the model and the command
  that links a projector.
- **What an image costs.** llama-server turns an image into prompt tokens by
  its pixels. [History truncation](#history-truncation) therefore counts each
  image at its estimated tokens (one per 32x32 pixels, at most 4,096; the cap
  when the size cannot be read from a PNG or JPEG header) times the
  chars-per-token ratio in use, in place of the length of its base64. A
  request that carried an image does not update that ratio, and the
  content-hash session id of a chat covers the images in its first user
  message, so the same words about two screenshots are two sessions.

Both routes that take images, `POST /v1/chat/completions` and
`PUT /v1/gglib/runs/{id}`, take a body of up to 32 MiB; a larger one is refused with
413 (`request_too_large`).

A paired device's turn on a hub chat does not carry its images in that body.
It sends each one first, to `POST /v1/gglib/attachments` (one PNG or JPEG, at most
8 MiB, 413 `image_too_large`), and names it in the turn by the id that
answers; see [`src/chats/`](src/chats/README.md).

### Inference Defaults Auto-Injection

On every `POST /v1/chat/completions` request the proxy resolves sampling
parameters through the same hierarchy used by every other surface:

```text
request params  →  profile  →  model defaults  →  global settings  →  model recipe
```

1. **Request params** — whatever `temperature`, `top_p`, `top_k`, `max_tokens`,
   `repeat_penalty`, `presence_penalty`, and `min_p` the client sent.
2. **Profile** — the named profile the request selected via `{model}:{profile}`,
   if any. See *Inference Profiles* below.
3. **Model defaults** — per-model `inference_defaults` a person set, stored in
   the model catalog (`ModelSummary::inference_defaults`).
4. **Global settings** — `Settings::inference_defaults`, read from the
   per-request settings snapshot (`settings_cache`).
5. **Model recipe** — a published or measured recipe stored on the model, or,
   for a `reasoning`-tagged model with neither, `InferenceConfig::reasoning_profile`,
   which is never stored.

There is no floor beneath them
([ADR 0022](../../docs/adr/0022-the-proxy-does-less.md)). A parameter no level
names is not sent, and llama.cpp's own default applies:
[ADR 0003](../../docs/adr/0003-defer-sampler-defaults-to-llama-cpp.md) finding 1
measured six of the old floor's values equal to the upstream default on the
pinned build, and ADR 0022 deferred the rest. `docs/sampling.md` has the table.

**`max_tokens` has no fallback**: because resolution force-writes every set
parameter, one here would cap every request that did not name its own. Left
unset, no `max_tokens` key is sent and llama-server generates until a stop
token or the context limit.

The proxy adds no `cache_prompt` key either. llama-server defaults it to `true`,
and a client's own `cache_prompt` passes through as any key gglib does not model
does (ADR 0022).

A request carrying a non-empty `tools` array is sampled like any other: its
temperature is the one the ladder resolved, and none is sent when nothing
names one.

Resolution runs through `InferenceConfig::resolve_with_profile`, the single
source of truth for the merge order.  The resolved values are aggressively
written into the forwarded request body (via `body_obj.insert`) so llama-server
receives fully-specified parameters rather than relying on its own defaults.

Client-supplied values form the top of the hierarchy but are **not** always
preserved. These rules take a key out of the forwarded body, all of them in
`erase_unadopted_client_keys`:

- **The trust gate.** With `trust_client_sampling` off (the default) only the
  client's own *budgets* survive — `CLIENT_AUTHORITATIVE_KEYS` in
  `request_pipeline::sampling`, currently `max_tokens` and
  `reasoning_budget_tokens`. Everything else the client sent is dropped from
  the layer *and* deleted from the forwarded body, so a key no layer below
  happens to set cannot ride past the gate ungoverned.
- **The budget alias, always.** llama-server accepts
  `thinking_budget_tokens` as a second spelling of `reasoning_budget_tokens`.
  gglib reads it — an unread name is a name the gate cannot govern — and emits
  the canonical key only, so the alias is removed whatever the trust setting
  says rather than left next to the force-inserted value.
- **A refused `reasoning_effort` — the only field a refusal deletes.** (The
  alias above is removed by a separate, unconditional rule, refused or not.)
  Values gglib cannot
  read are otherwise forwarded exactly as sent, because llama-server rejects
  them too and its HTTP 400 naming the field is a better answer to the client
  than a silent rewrite (`top_k: "5"` still earns one). `reasoning_effort` is
  the exception: upstream refuses only a level the template rejects, so a
  refused `"banana"` left in the body is not rejected downstream — it is
  rendered into the prompt. Every refusal, deleted or not, is reported in
  `client_fields_rejected`.
- **A `reasoning_effort: "none"`, on both sides of the gate.** In any case,
  it is read as a budget of `0` in the client's layer, over any budget the
  client sent beside it, and reported in `client_fields_rejected` as
  normalised. Its key is removed: the resolved budget is sent in its place,
  with `enable_thinking: false` as below, and gglib never forwards `"none"`.

One key is added rather than taken out. A request whose budget resolves to
`0` is also sent `chat_template_kwargs.enable_thinking: false`, merged into
the client's own kwargs, so the template stops asking for the thinking the
sampler cuts off (stage 4b, `request_pipeline::thinking_off`; ADR 0007's
2026-11-16 amendment). gglib's own Thinking-off turns arrive here as a
client's `reasoning_budget_tokens: 0`, so any client's does the same.

### Inference Profiles

A client selects a named sampling profile by suffixing the model it asks for —
`qwen3.6:coding`.  Profiles are global (one `coding` profile applies to every
model) and sparse (unset parameters fall through to the model's own defaults).
They are stored in `Settings::inference_profiles` and edited via
`gglib config profile` or the GUI settings panel.

`gglib_core::request_pipeline::resolve_route` decides what a requested id means, first match wins:

1. No `:` in the id → **bare model**, without touching the catalog. This is
   every request from a client that does not use profiles, so they pay nothing.
2. The full id resolves in the catalog → **bare model**. A real model whose name
   contains a colon (Ollama-style `name:tag`) always beats a profile reading, so
   adding a profile can never shadow an existing model.
3. The suffix after the last `:` matches a configured profile → **profiled**.
4. The base resolves in the catalog → **404 `profile_not_found`**.
5. Otherwise → bare, leaving the existing model-not-found path to report it.

Step 4 is deliberate: silently falling back to the bare model would let a coding
agent whose profile was renamed keep working while quietly sampling at the wrong
temperature.  That branch cannot distinguish a deleted profile from a model tag
that was never in the catalog, so the error names both readings and lists the
profiles that do exist.

Everything downstream — the model launch, dashboard registration, metrics, cache
keys — uses the model the base resolves to, so a profile never launches a second
llama-server or invalidates the KV cache.

Profiles with `list_in_models` set are advertised in `/v1/models` as
`{model}:{profile}`, inheriting the base model's `context_window`,
`gglib_id` and `quantization`, with `profile` naming the profile.  Listing is
opt-in per profile because the full cross product would swamp a client's model
picker; unlisted profiles remain usable by name.

### Settings Snapshot

Settings are read once per request from `settings_cache::SettingsCache`, a
snapshot refreshed at most once every 5 seconds, rather than queried per
request.  A TTL rather than invalidation-on-write because the CLI writes the
same `SQLite` file from a separate process, which an in-process hook could never
observe.  A failed load never fails a request: it serves the last good snapshot,
or defaults if there is none.

## Usage

This crate is used by `gglib-runtime`'s `ProxySupervisor`, by `gglib-ffi`'s `serve` (the engine an app serves) and by the agentic eval's proxy arm in `gglib-app-services`. Each binds a `TcpListener` and passes it to `gglib_proxy::serve()` in a `ServeConfig`, along with port trait implementations. Every field of the config is set by name and none has a default:

```rust,ignore
use gglib_proxy::ServeConfig;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

let listener = TcpListener::bind("127.0.0.1:8080").await?;
let cancel = CancellationToken::new();

gglib_proxy::serve(ServeConfig {
    listener,
    default_ctx: Some(4096), // default context size
    runtime_port,            // Arc<dyn ModelRuntimePort>
    catalog_port,            // Arc<dyn ModelCatalogPort>
    mcp,                     // Arc<McpService>
    cancel,
    // ...and the thirteen other fields
}).await?;
```

[`src/serve_config.rs`](src/serve_config.rs) documents each field, and `tests/fixtures/spawn.rs` builds a complete one over mock ports.

## Streaming

SSE responses are forwarded with proper headers:
- `Content-Type: text/event-stream`
- `Cache-Control: no-cache`
- `Connection: keep-alive`

The proxy preserves upstream headers (minus hop-by-hop) and strips `Authorization`.

### The context reading

A streamed reply's usage frame says, to a client that asked, how large the
context was and how much of the conversation did not fit. Inside `usage`,
beside the upstream's counts:

- `context_size` — the context the server that answered was launched with
  (the admitted target's `effective_ctx`, so a reply made after a swap or a
  retry names the server that made it). Never the `/v1/models` figure, which
  is advertised 8% low on every entry and starts from a running server's
  context only for the model loaded when the list was read.
- `trimmed_messages` — how many messages [history truncation](#history-truncation)
  replaced with its placeholder in this request. Left out when it replaced
  none: never `0`.

```json
{"choices":[],"created":1729000000,"id":"chatcmpl-5b1e","model":"qwen3.6","object":"chat.completion.chunk",
 "usage":{"completion_tokens":96,"context_size":8192,"prompt_tokens":812,"total_tokens":908,"trimmed_messages":3}}
```

A client asks by setting `return_progress: true` in its own body, the key
that also gets it `prompt_progress` frames. The proxy forces that key
upstream for every streamed request, so what decides is what the client
sent, read before the override. A client that did not send it gets
llama-server's usage frame with nothing added; chat runs
set the key for every client, so a chat run's usage frame carries the reading.
A reply that is not streamed carries none. The two names are `ContextReading`'s
(`gglib_core::domain::agent`), which an agent run's `turn_usage` event
carries flat, so one decoder reads both. The rule a client draws by is in
[the client guide](../../docs/clients.md#context-reading).

### When the upstream stops talking

A streamed chat completion has three bounds on a silent upstream. None is
configurable.

| Bound | Value | What it times | What the client gets |
|-------|-------|---------------|----------------------|
| First byte | 300 s a cycle | The wait for llama-server's response headers, that is, for a slot. Extended while another request is being served; otherwise retried twice, or not at all while a recycle is pending | A notice, `upstream_timeout`, `[DONE]` |
| Idle | 300 s | Each read of the reply once it has begun. Time spent waiting on the client, or on a repair re-issue, does not count, and nor does llama-server's `:` keep-alive comment once tokens flow (it is passed on to the client) | The answer so far, a notice, `upstream_timeout`, `[DONE]`; only `[DONE]` if the answer had already finished |
| Repair re-issue | 60 s | The second request of a tool-call repair | The original tool call |

A stall after the first generated token (content, reasoning or a tool call)
asks for the model to be recycled at once, and the stalled stream ends, freeing
the model. The recycle is carried out by the next request that finds nothing in
flight and no agent run holding the model, including one that was waiting in
admission behind the stalled stream.
A stall before the first token only strikes, like an empty response: prefill
sends a progress frame after each 2048-token batch, and a host that prefills
slower than about 6.8 tokens a second can take longer than the idle bound
between two of them. A client that did not ask for those frames is sent an SSE
comment, `: prefill <processed>/<total>`, in place of each one, so a client that
gives up when no bytes arrive stays connected through a long prefill unless one
batch outlasts its timer. Stalls are counted in `upstream_health.total_stream_stalls`
on the dashboard.

None of these bounds a client that stops reading. A client that closes its
connection before the first generated token, while the proxy waits for
llama-server's response headers or for the next bytes of its reply, is noticed
at once: the proxy drops its request to llama-server and the stream ends,
freeing the model. The turn is not counted as a stall or as an empty response,
and its KV cache is not saved. After the first token, a client that closes its
connection is noticed at the next frame sent to it. If llama-server has gone
silent by then, the idle bound still ends the stream, and the stall is counted
and asks for a recycle as above. During a tool-call repair's re-issue, the next
frame is a keepalive sent every 15 s, or the tool call once the re-issue ends,
at most 60 s later. A client that vanishes without a FIN is not seen to leave,
and once 32 frames queue for it each send waits for it to take one. A send that
waits 300 s, as long as the idle bound gives the upstream, ends the turn as a
departure, freeing the model; a client that reads slowly but keeps reading is
never cut, since the wait is timed per frame.

A chat completion that does not stream, and an embeddings request, are bounded
as a whole, because llama-server sends such an answer only once it is complete:
30 minutes, the 300 s a streamed reply gets to begin plus 25 minutes to
generate. A request that outlasts it is dropped, freeing the model, and the
client gets HTTP 504 with `upstream_timeout`, the code a stream's error frame
carries.

## MCP Streamable HTTP Gateway

The proxy includes a built-in [MCP Streamable HTTP](https://modelcontextprotocol.io/specification/2025-03-26/basic/transports#streamable-http) gateway at `/mcp`. This lets any MCP-compatible client (including `OpenWebUI`) discover and invoke tools from gglib's configured MCP servers — no separate `mcpo` process or Python dependency required.

### How it works

1. Client sends `POST /mcp` with a JSON-RPC `initialize` request
2. Server returns capabilities and an `Mcp-Session-Id` header
3. Client sends `notifications/initialized` to confirm
4. Client calls `tools/list`, which returns the three meta-tools (`search_tools`, `get_tool_schema`, `invoke_tool`), not every server's tools
5. Client calls `tools/call` with `invoke_tool` to invoke a tool by its qualified name (response is SSE). The server's content items come back as items: text as text, an image with its base64 `data` and `mimeType`, any other kind as a text item naming it
6. Client sends `DELETE /mcp` when done

Tool names are qualified as `{server_name}__{tool_name}` so tools from different MCP servers never collide.

### Drawing

`builtin` is not a server: it is where the gateway lists gglib's own tools, and no MCP server can be given that name. There is one, `builtin__generate_image`, and it is off unless switched on: Settings, or `gglib config set mcp-drawing true`. While the switch is off, or nothing here can draw (a proxy outside the daemon, no image runtime, no image model to choose), `search_tools` and `get_tool_schema` do not know the tool, and an `invoke_tool` that names it anyway is refused with the reason before anything is drawn.

Its arguments are `prompt` (required), `size` as `WIDTHxHEIGHT`, `n` from 1 to 4 and `seed`; the image model is this machine's own choice. The result is one `image` item per image, base64 PNG, then one text item saying what was drawn. gglib stores none of it. A render takes minutes, so a `tools/call` that carries `_meta.progressToken` gets `notifications/progress` messages on the same SSE response before the result: `progress` rises with each wait the render reports before its first step, then with each new step and stage (a wait once steps have begun, and a step reported twice, send nothing), `total` appears once the first step has said how many there are, and `message` says where it has got to ("sampling step 3 of 20, image 1 of 1"). A call with no token gets only the result. A client that disconnects abandons the render.

### Configuring `OpenWebUI`

When running the proxy (e.g. `gglib proxy --port 8080`), configure `OpenWebUI` with:

| Setting | Value |
|---------|-------|
| **`OpenAI` API Base URL** | `http://localhost:8080/v1` |
| **MCP Server URL** | `http://localhost:8080/mcp` |

Both chat completions and MCP tools are served from the same proxy — a single connection point for all gglib capabilities.

### Testing with curl

```bash
# Initialize a session
curl -X POST http://localhost:8080/mcp \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"curl","version":"1.0"}}}'

# List tools (use the Mcp-Session-Id from the response above)
curl -X POST http://localhost:8080/mcp \
  -H 'Content-Type: application/json' \
  -H 'Mcp-Session-Id: <session-id>' \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
```
## Error Handling

| Status | Condition |
|--------|-----------|
| 503 | Model is loading (retry after) |
| 502 | Failed to connect to llama-server |
| 404 | Model not found (`model_not_found`), or no route serves the path (`unknown_route`) |
| 405 | The route does not take the method (`method_not_allowed`); `Allow` lists the ones it does |
| 409 | A shutdown asked of a proxy that runs outside the daemon (`no_daemon_to_stop`) |
| 400 | Context window budget exceeded after truncation (also the answer when a *tripped* conversation cannot be trimmed to fit) |
| 400 | A message carries an image and the model has no projector linked (`model_cannot_read_images`) — see [Images](#images) |
| 400 | A body, query or path segment that does not read, or a bad `X-Gglib-Session-Id` (`invalid_request`) |
| 413 | The body of a chat completion, an image request or a run is over 32 MiB, or an embeddings request's, a load's or a shutdown's over 2 MiB (`request_too_large`) |
| 504 | A chat completion that does not stream, or an embeddings request, outlasted its total bound (`upstream_timeout`) — see [When the upstream stops talking](#when-the-upstream-stops-talking) |
| 401 | A key is configured and the request does not present it, or presents another (`invalid_api_key`) |
| 403 | Refused by a guard: `host_not_allowed`, `origin_not_allowed`, `device_not_paired`, `device_not_named` or `mcp_not_allowed_over_tunnel` |
| 500 | Internal error (`internal_error`) |
| 507 | A chat model's weights and its smallest context need more memory than this device gives a model (`model_does_not_fit`) |

Every one of these answers is `{"error": {"message", "type", "code"}}`, whatever
refused (a route, a guard, an extractor, the router's fallback); `src/refusal.rs`
writes the ones no handler does. Past its guards, the MCP gateway at `/mcp`
answers in JSON-RPC, or with a bare status as MCP's transport does.

Every `code` this proxy writes, its runs' included, is listed with its type,
status and meaning in [`docs/error-codes.json`](../../docs/error-codes.json).
The table it is rendered from, `src/error_codes.rs`, is checked by its tests
against the codes the crates write.

## History Truncation

### Problem

Client-side context compaction can be broken for custom OpenAI-compatible
endpoints. When a local model calls tools, each tool response is permanently
embedded in the chat history by the client. After several tool-heavy turns the
prompt balloons past the local model's context window, causing it to fall into
repetition or logic loops.

### Defence

On every `/v1/chat/completions` request, the proxy applies a stateless
truncation pass **before** forwarding to llama-server. The pass itself is
stage 3 of `gglib_core::request_pipeline` and is shared with the in-process
agent path; what is proxy-specific is the budget it is given and the HTTP
status it maps its failure to.

| Constant | Value | Meaning |
|----------|-------|---------|
| `TOOL_CONTENT_THRESHOLD_CHARS` | **2,000** chars | Minimum per-message content length eligible for replacement |
| `PROTECTED_TAIL_COUNT` | **8** messages | Most-recent messages always preserved |
| `CHARS_PER_TOKEN_APPROX` | **4** | Static token→char factor, used until a model has been calibrated |

The budget is `effective_ctx × chars_per_token` — **the model's capacity and
nothing else**. There is no floor: a 4,096-context model gets a ~16,000-char
budget and a 262,144-context model gets a ~1,000,000-char one. (A 240,000-char
floor used to be applied here. It was proxy policy dating from when
`/v1/models` advertised a fixed 60,000-token window, and it silently handed
small-context models a budget many times their real capacity.)

The `chars_per_token` factor is a per-model value calibrated from real
`usage.prompt_tokens` counts (see
[`token_calibration.rs`](src/token_calibration.rs)), falling back to the static
default of 4 until a model has been observed. This is the one input where the
proxy knows better than the shared pipeline's default: in-process callers have
no live serving context and no usage frames to learn from, so they use the
model's nominal `context_length` instead.

**Algorithm:**

1. **Budget gate** — while the whole payload fits within budget it is
   forwarded **unchanged**; no history is elided while there is room. The
   payload is measured in wire bytes, except that an image counts as its
   estimated tokens times `chars_per_token` (see [Images](#images)).
2. **Oldest-first trim** — only when over budget, unprotected `role: "tool"` /
   `role: "assistant"` messages whose text exceeds 2,000 characters, in
   either content shape, are replaced **from oldest to newest**, stopping once the
   savings reach the quantized watermark target, with a line for its role:

   > `[Raw tool output truncated by proxy to maintain context window. Rely on your previous observations.]`

   for a tool result, and for an assistant reply:

   > `[An earlier assistant reply was shortened to fit the context window.]`

3. `role: "system"` messages and the last 8 messages are never modified.
4. Array-form content (multi-part messages) is elided part by part: each text
   part becomes the placeholder and the parts that are not text stay in
   place. `tool_calls` fields are never touched.
5. If the payload still exceeds the budget after every eligible message is
   trimmed, the request is **rejected** with HTTP 400:
   ```json
   {
     "error": {
       "type": "context_length_exceeded",
       "code": "context_length_exceeded",
       "message": "Context window limit reached. Please start a new conversation."
     }
   }
   ```

**Zero blast radius:** On JSON parse failure the original body is forwarded
unchanged; the upstream llama-server produces its own diagnostic.

## Loop & Stagnation Defence

### Problem

The built-in agent loop (`gglib-agent`) aborts a run when the model repeats
the same tool-call batch back to back **and keeps getting the same answer
back**, or repeats the same prose too often in a short span. A repeat
whose answer changed is an agent polling for output, not a loop. External
agentic clients
(Cline, Roo Code, Copilot BYOK) run their loop client-side, where those guards
never execute — a model looping in such a session burns a model swap plus a
full generation per stuck turn, and nothing in the system notices except the
user watching the output.

### Defence

On every `/v1/chat/completions` request, once the requested model has resolved
and before admission, the proxy walks the replayed `messages[]` history through
the **same** `LoopDetector` and `StagnationDetector` the agent path uses (they
live in `gglib_core::domain::agent` precisely so the two paths cannot drift —
the same sharing discipline as the request pipeline). Agentic clients resend
the full conversation every turn, so the scan is stateless: no session store,
no TTL.

| Signal | Threshold | Source |
|--------|-----------|--------|
| Identical tool-call batch (FNV-1a signature over canonicalized args), repeated back to back **and answered the same way** | 3rd consecutive occurrence aborts | `AgentConfig::default().max_repeated_batch_steps` |
| The same, where the answer keeps changing — an agent polling for output | never aborts if read-only *and* free to repeat; 16th aborts otherwise, `navigate`/`click`/`fetch_webpage` included (matched on whole name segments, so a camelCase `browserNavigate` is missed — see `is_costly_batch`) | `.max_observation_steps`, reused as the ceiling; `is_costly_batch` for the exclusions |
| Identical batch of observation-only (read-only) tools — browser `snapshot`/`screenshot`/`navigate`/`click`, and coding-agent `read_file`/`list_dir`/`grep_search`/`search_files` and friends, repeated back to back and answered the same way | 16th consecutive occurrence aborts | `AgentConfig::default().observation_tools`, `.max_observation_steps` |
| Identical assistant **prose**, within a sliding window of `max_stagnation_steps × 4` turns. A turn that called a tool is not counted at all — narration is not stagnation. Still catches A→B→A→B oscillation in the prose | exceeds `max_stagnation_steps` (default 5) | the persisted `max_stagnation_steps` setting, shared with the agent path |

**A user turn resets both detectors.** On the agent path that is structural —
`AgentLoop::run` is invoked once per user message and builds a fresh `Guards` —
so only the proxy, which walks one detector across a whole replayed
conversation, has to be told. Without it a person asking three times for the
same failing build was refused on the third, while the identical conversation
through `gglib-agent` was not. See
[ADR 0011](../../docs/adr/0011-stagnation-is-about-prose.md).

**The verdict is about the newest turn.** A trip counts only
while the newest turn the detector judged belongs to the run that tripped: a
different batch, or a person speaking and the model answering, clears it, and
a turn that calls a tool clears a stagnation trip. A
user turn with nothing after it does not, so a client that appends one to every
request cannot clear a trip by doing so. See
[ADR 0021](../../docs/adr/0021-the-loop-guard-ends-the-loop.md).

The guard is one switch, `loop-guard`, on unless set to `false`. A run's
first trip **forwards** the request with a fixed note
appended to the last message's content behind a `[gglib loop guard]` marker,
saying what repeated and how often: the request therefore pays the admission
and model-swap cost it used to be refused ahead of, and a client with
no recovery path from a 400 gets something it can act on. If the same run
trips again on a later request, the model was told and kept repeating, so
the proxy **ends the run**: it does not forward that request, and answers it
with a finished assistant message (status 200, `finish_reason: "stop"`, no
tool call) saying the run was stopped by gglib's loop guard. Every agentic
client seen so far ends its loop on a turn with no tool call. A request that
ends with a user turn after the trip is noted rather than ended: a person may
have spoken. Switched off, the guard does not scan at all.

It catches only the exact same tool calls answered the same way, or the
same reply. A loop whose calls vary — the same search with a different query
each time — is not caught, and the guard and its thresholds are outside the
[v1 promise](../../docs/compatibility.md).

The note is delivered inside the last message rather than as a trailing
`system` message because a `system` message at the tail raises on Qwen3.5,
two Mistral-family templates and Apertus, is hoisted to the head of the prompt
by the `DeepSeek` family and three others, and is silently dropped by gpt-oss and
four more — 63 of 101 renderable template × tail pairs land it where it was
put, against 99 for the in-content delivery. Measured with minijinja over
llama.cpp's bundled templates (65 of the 69 compile there), not against a
model, and the four templates that decided it are kept as a test; the full
table is not re-derivable from this tree. The one limit: a template with no
branch for the `tool` role drops the whole last message on an agentic tail,
and the note with it.

The escape hatch — `loop-guard false` — is for a client that
legitimately repeats identical batches with nothing in between.
(Replaying identical batches across a history no longer trips it — the count
is back to back, and a repeat whose answer changed is not counted at all. A
batch that went unanswered, or was answered only in part, cannot be compared
and is counted as a repeat: an answer nobody can read is not evidence of
progress. See [ADR 0010](../../docs/adr/0010-the-loop-guard-reads-what-came-back.md).) Detection lags the agent
path's per-iteration check by one turn (the history at turn N shows responses
1..N-1), so a runaway session is capped at threshold+2 turns — one
generation with the note, then the ending. The lap a client can fall into while re-asking for the same
result, with varying prose and small tool calls in between, trips neither
detector, so nothing caps it ([ADR 0021](../../docs/adr/0021-the-loop-guard-ends-the-loop.md)).

One shape gets neither. A conversation that trips the guard **and** cannot be
trimmed into the context budget is noted — the note is built and appended
first — and then refused as `context_length_exceeded` inside the forward, so
nothing is sent and the client sees a terminal 400 with no note at all. That
is by construction the shape most likely to trip the guard, long and
repetitive, and it is the one case where the note buys nothing. The
trip is still counted.

Because the note is appended *before* the budget is measured, its own
characters count against that budget: a loop note adds 245–486 characters and
a stagnation note about 206. A tripped conversation sitting inside that band of
the ceiling is forwarded with the guard off and refused with it on. Narrow,
and the same shape was already one turn from the ceiling.

**Fail-open:** an unparseable body passes (request routing already validated
the JSON), and a tool call whose `arguments` string is malformed is hashed as
the raw string rather than rejected — the guard is protection, not validation.
Tripped requests are visible on the dashboard as `loop_guard_trip` in
`recent_requests`, which names the detector that raised the trip (`"loop"` or
`"stagnation"`) and is `null` for a request that did not trip at all. A
request the guard *noted* was let through and still names its detector —
that is the point of the field since #1052. A request the guard *ended* also
sets `loop_guard_ended`.

Every decision is also written to the loop guard's log in gglib's database,
which outlives the daemon: a row per request the guard noted or ended (an
ended request's row reads as a noted one: the log has no column that tells
them apart), and, per UTC day, model and gglib build (its version and the
commit it was built from), a count of the
requests it scanned (nothing is scanned with the guard off). Read it with `gglib proxy trips`,
`GET /api/proxy/loop-guard-trips`, or the panel under the setting. A row is the
guard's decision, not a delivery — a noted request can still reach the model
without its note (a template with no `tool` branch), or not at all (the
context budget, an embedding model, a failed admission, a failed retry). The
dashboard counts those too, except the embedding model and the failed
admission, so the log can count more
than the dashboard's `loop_guard_trips`. It can also count fewer: a decision the
writer could not queue is lost while its scan is kept, which reads as fewer
trips over the same scans, and only a warning in the daemon's log says so. No
conversation text is kept: the batch signature and the session id are stored
as the first 16 hex digits of their SHA-256, stable correlation keys that
anyone holding the data directory can match against a guess, not a privacy
boundary; the model name is the catalog's name for the model the request
resolved to, bounded to 256 characters. Rows are kept 90 days. Only this
proxy's scan writes it: the agent loop runs the same
detectors and counts its decisions into the dashboard's `agent_guard_*`
fields, never into this log, so a reading taken here is the proxy path's
alone ([#1091](https://github.com/mmogr/gglib/issues/1091)).

## Proxy Dashboard

```text
GET /v1/gglib/proxy/status         (JSON snapshot)
GET /v1/gglib/proxy/status/stream  (SSE, hydrate-then-stream)
```

Both endpoints return the same [`DashboardSnapshot`](src/dashboard.rs) shape
— the single, unified data contract consumed by both `gglib proxy dashboard`
(CLI, `crates/gglib-cli/src/handlers/proxy_dashboard/`) and the web GUI's
Diagnostics › Live (`src/places/diagnostics/live/`).

- `GET /v1/gglib/proxy/status` returns one snapshot, computed on demand.
- `GET /v1/gglib/proxy/status/stream` is a Server-Sent Events stream: the first
  event is always the current snapshot (hydration), followed by a fresh
  snapshot roughly once per second for as long as the client stays
  connected (via [`gglib_broadcast::Broadcaster::subscribe_with_hydration_until`],
  see `crates/gglib-broadcast`). A proxy served with `ServeConfig.dashboard` off
  runs no publisher: its stream sends the hydration event and nothing after
  it. Keepalive comments (`: ping`) are sent every 30s
  on idle connections; native `EventSource` clients (browsers, and this is
  what the web GUI uses) ignore these transparently.

### Response shape

```json
{
  "active_connections": [
    {
      "id": "5b1b6f0e-9b1a-4e9a-8f7b-9c9f9a9b9c9d",
      "model_name": "qwen-3b",
      "started_at_secs": 1749283200,
      "is_streaming": true,
      "num_ctx": 8192,
      "phase": "processing_prompt",
      "prompt_processed": 512,
      "prompt_total": 2048,
      "prompt_cached": 0,
      "prompt_time_ms": 340
    }
  ],
  "slots_available": true,
  "slots": [
    {
      "id": 0,
      "id_task": 7,
      "n_ctx": 8192,
      "is_processing": true,
      "n_past": null,
      "cache_tokens": null,
      "next_token": { "n_decoded": 512 }
    }
  ],
  "slots_status": null,
  "recent_requests": [
    {
      "model_name": "qwen-3b",
      "payload_chars_before": 52000,
      "payload_chars_after": 8400,
      "messages_truncated": 3,
      "was_clamped": false,
      "recorded_at_secs": 1749283200,
      "completion_tokens": 212,
      "reasoning_chars": 640,
      "tool_calls": 2,
      "finish_reason": "tool_calls",
      "generation_ms": 4180
    }
  ],
  "total_requests": 42,
  "cache": {
    "disk_enabled": true,
    "disk_suppressed_for_model": true,
    "ram_budget_mb": 70008,
    "ram_state": "healthy",
    "needs_attention": true,
    "warnings": [
      "Disk cache offloading is disabled for this model — its attention keeps only part of the token history, which llama-server's slot files can't restore."
    ],
    "usage": {
      "reporting_requests": 3,
      "unreported_requests": 0,
      "prompt_tokens": 30342,
      "cached_tokens": 29450,
      "last_prompt_tokens": 10000,
      "last_cached_tokens": 9500
    }
  }
}
```

#### `DashboardSnapshot`

| Field | Type | Description |
|-------|------|-------------|
| `active_connections` | array | Every currently in-flight `/v1/chat/completions` and `/v1/embeddings` request |
| `slots_available` | `bool` | `true` if the running llama-server's `/slots` endpoint is reachable and enabled |
| `slots` | array | Per-slot context usage; empty unless `slots_available` is `true` |
| `slots_status` | `string \| null` | Reason `slots` is empty (disabled via `--no-slots`, or the poller's last connect/timeout/parse error); `null` when `slots_available` |
| `recent_requests` | array | Last ≤ 20 requests processed by the truncation pipeline, oldest-first |
| `total_requests` | `u64` | All requests since proxy start, including evicted ones |
| `cache` | `object \| null` | Prompt-cache configuration for the running model; `null` until the first request resolves one |
| `dialect_residue_total` | `u64` | Requests whose client-visible output carried tool-call markup llama-server left unparsed; eviction-safe |
| `tool_repairs_attempted` | `u64` | Turns whose tool call failed schema validation and was re-issued with `tool_choice: "required"`, counted whether or not the re-issue worked |
| `tool_repairs_succeeded` | `u64` | Of those, the ones that produced a conformant call. The **ratio** is the number worth watching — many attempts with few successes means `required` is not fixing what the model gets wrong, a different problem from an unconstrained `auto` path |
| `upstream_health` | `object` | Degradation watchdog counters since proxy start: the current strike streak (`consecutive_strikes`), and totals of empty responses, upstream errors, stream stalls, first-byte timeouts, client aborts, proactive recycles and recycles not carried out |
| `per_model_defects` | `object` | Per-model defect counts, keyed by the name of the model a request resolved to — see below |
| `launch` | `object \| null` | What the running model's launch decided, and why: the record the CLI banner prints at startup, with the fit its context was sized by; `null` until a request has resolved a model — see below |
| `admission` | `object` | Which models hold VRAM slots, what is queued behind them, and why the second slot is or is not in use; read live from the runtime on every snapshot |
| `sampling_audit` | `object` | Whether the sampling gglib resolved is what llama-server applied, or that nothing is in a position to know; also the reasoning controls gglib decided and the client field names the trust gate dropped |

#### `launch` (`LaunchNarration`)

`model_name`, `quantization`, `weights_bytes`, and `decisions`: the banner's
rows in order, each a `label`, a `value` and the `source` it came from.

`fit` is the context fit the launch was sized by, the record `gglib model
explain` shows for a launch not yet made. It is `null` for an image model and
for a launch made with the fit switched off (`GGLIB_DISABLE_CONTEXT_FIT`), and
absent from a hub older than the field. Its keys are `snake_case`, like the
rest of this document (`plan.fit` on `GET /api/models/{id}/explain` is the
same record in `camelCase`):

```json
"fit": {
  "serves_at": 131072,
  "source": "fitted_to_hardware",
  "fitted": 131072,
  "budget_bytes": 103079215104,
  "weights_bytes": 4280000000,
  "kv_bytes_per_token": 78336,
  "kv_bytes": 10267656192,
  "trained_ctx": 262144,
  "unsnapped": 262144,
  "sentence": "Fits this machine with 128K context, of 256K trained.",
  "note": "fits (13.55 GiB of 86.40 GiB usable)",
  "figures": [
    { "label": "memory", "value": "fits (13.55 GiB of 86.40 GiB usable)", "source": null },
    { "label": "device budget", "value": "96.00 GiB", "source": null }
  ]
}
```

`budget_bytes`, `weights_bytes`, `kv_bytes_per_token` and `unsnapped` are what
the fit worked from and reached before snapping to a rung (`fitted`); each is
`null` when it could not be read. `figures` is the same in words, one row a
figure (seven when every figure is known; two are shown). The banner prints
one row of it, and none when the fit reached no figure:

```text
    fit       262144 unsnapped  (of 96.0 GiB, 4.0 GiB weights, 77 KiB/token)
```

The fit appears once for each narration in the document: `launch.fit` for the
model the endpoint last resolved, and `admission.slots[].launch.narration.fit`
for each resident.

#### `per_model_defects`

The fleet totals above answer *"is something wrong"*; this answers *"with which
model"*, which is the only form the answer is actionable in. Each value carries
`requests` (the proxy path's denominator) plus `loop_guard_trips`,
`loop_guard_loops`, `loop_guard_stagnations`, the agent path's four —
`agent_guard_scanned`, which is that path's own denominator, with
`agent_guard_trips`, `agent_guard_loops` and `agent_guard_stagnations` —
`repairs_attempted`,
`repairs_succeeded`, `stream_errors`, `truncated_generations`,
`empty_responses`, `reasoning_only`, `dialect_residue`,
`unvalidatable_schemas`,
`identical_result_repeats`, `repeats_not_evaluated` and `repeats_rescued`.

Five shapes worth knowing before reading them:

- **`reasoning_only` is counted *inside* `empty_responses`**, not beside it.
  The turn was empty from the client's point of view either way; the
  distinction is *why*. Adding them double-counts.
- **Only a loop-guard trip bumps `requests`.** A trip is the one signal that
  has to count its own denominator: an ended run is not forwarded, and a
  noted request's forward snapshot carries the trip rather than a plain
  request. Every other *defect* counter describes a turn that was already
  counted when it was forwarded. One
  trip bumps two counters besides: `loop_guard_trips`, and whichever of
  `loop_guard_loops` and `loop_guard_stagnations` names the detector that
  raised it. The first is the sum of the other two, so adding all three
  double-counts. They say which detector, not which path — the path is which
  field the count lands in. These four are this proxy's pre-dispatch scan.
  Since [#1091](https://github.com/mmogr/gglib/issues/1091) the agent loop's
  own detectors are counted too, in `agent_guard_trips` and its three
  companions, and they are deliberately not folded in here: a noted proxy
  trip is an intervention the conversation survives, and an agent
  trip ends the run. `agent_guard_scanned` is their denominator, and
  `requests` is not — an agent turn is not a proxy request.
- **`identical_result_repeats` is not a defect, and does not bump
  `requests`.** It counts turns whose newest tool-call batch repeated the one
  before it and got an equal result back — a fact about the
  conversation, not a fault in the model. It is recorded at the guard, after
  the model has resolved but before admission, so a request that is later
  refused — an embedding model, a failed admission — can carry one without
  ever counting as a request.
- **`repeats_not_evaluated` is the one that makes a zero above readable.** It
  counts turns that repeated a batch whose results could not be compared —
  a client that omits `id` on replayed tool calls, results that are not
  contiguous after the assistant turn, a parallel batch answered in part.
  Without it, an instrument that never joined a single result would be
  indistinguishable from a fleet with nothing wrong, and a decision rests on
  telling those apart.
- **`repeats_rescued` is a fact about gglib, not about the conversation.** It
  counts turns where a repeated batch got a *different* answer and the loop
  guard declined to act on that basis. The two counters above are computed from
  a session-wide map keyed by signature; this one comes from the detector's own
  run-scoped outcome, so it is a third instrument rather than a third view of
  one, and a turn can be both. It exists because
  [ADR 0010](../../docs/adr/0010-the-loop-guard-reads-what-came-back.md)
  promoted the results join from an observation to a policy input, and a kill
  criterion nobody can read is not one: if this dwarfs
  `identical_result_repeats` in real use, the join is being defeated by output
  that carries a clock rather than measuring progress.

Process-lifetime and reset on restart, deliberately — see
[ADR 0006](../../docs/adr/0006-recover-dont-predict.md). The loop guard's
decisions alone are also kept across restarts, in a log of their own (see
[Loop & Stagnation Defence](#loop--stagnation-defence)): `loop_guard_trips`
here counts one run's snapshots, the log counts decisions across runs, and
the two can differ. Nothing acts on them
automatically; they are diagnosis. `gglib proxy dashboard` renders them, listing
only models with something to report. A model with no faults can still earn a
line on the two observational counters alone, printed under an `observed`
heading below the defect rows — that model is the one they exist to surface,
and filtering it out would hide it. The section is titled *Per-model signals*
rather than *Defects* for the same reason.

#### `cache` (`CacheStatus`)

The fields directly on this object are configuration — resolved when a model
launches, changing only on a model swap. Measured per-request reuse lives
under [`cache.usage`](#cacheusage-cacheusage).

Replaces the former top-level `cache_enabled` boolean; `cache.disk_enabled`
carries the same information.

| Field | Type | Description |
|-------|------|-------------|
| `disk_enabled` | `bool` | Whether disk KV slot persistence is enabled on this proxy instance (`--cache` + `--slot-dir`) |
| `disk_suppressed_for_model` | `bool` | Disk layer enabled proxy-wide but skipped for this model (sliding-window/hybrid/recurrent attention). Always `false` when `disk_enabled` is `false` |
| `ram_budget_mb` | `u64 \| null` | Resolved `--cache-ram` budget; `null` when no flag was emitted and llama-server's own default applies |
| `ram_state` | `"healthy" \| "low" \| "disabled_insufficient_ram" \| "disabled_by_user" \| "llama_default"` | Budget health, for styling |
| `needs_attention` | `bool` | Whether anything here warrants surfacing. `false` for healthy budgets *and* for a cache the user deliberately disabled |
| `warnings` | `string[]` | Ready-to-render lines; empty when nothing is wrong. A low budget on a suppressed-disk model yields both warnings, since fixing one still leaves the other |
| `usage` | `object` | Measured prompt-cache reuse — see below |

#### `cache.usage` (`CacheUsage`)

Prompt-cache reuse measured since the proxy started, sourced from
`usage.prompt_tokens_details.cached_tokens` (llama.cpp's
`n_prompt_tokens_cache`). Both the streaming and non-streaming forward paths
report, so neither is silently missing from the totals.

**Scope: every `/v1/chat/completions` request this endpoint forwards.** Chat
is a client of the endpoint: a turn on one of the daemon's chats, from the
GUI, a paired phone or a phone-kept chat run with builtins, sends each of its
requests here, with the endpoint's key, as any client does. So its reuse is in
this one "Prompt cache" figure, beside every other client's, and there is no
second, agent-path figure: a turn is shaped, guarded, admitted and counted
here like the rest.

Raw counts only. Nothing is derived or extrapolated — in particular there is
no "time saved" figure: reuse is measured exactly, but what it saved depends
on a prefill that never ran. A consumer wanting a hit rate can divide two
numbers that are both real.

| Field | Type | Description |
|-------|------|-------------|
| `reporting_requests` | `u64` | Completed requests whose upstream reported a cached-token count — the denominator for the token totals below |
| `unreported_requests` | `u64` | Completed requests whose upstream omitted the field. Excluded from every other figure, so a server that never reports can't look like a cache that never hits |
| `prompt_tokens` | `u64` | Total prompt tokens across `reporting_requests` |
| `cached_tokens` | `u64` | Total prompt tokens served from cache. Always `<= prompt_tokens` (an upstream figure above it is clamped) |
| `last_prompt_tokens` | `u32 \| null` | Prompt tokens in the most recent reporting request; `null` before any |
| `last_cached_tokens` | `u32 \| null` | Tokens reused in that same request. A `0` here is a measured full re-prefill, not missing data |

#### `active_connections[]` (`ActiveConnectionSnapshot`)

| Field | Type | Description |
|-------|------|-------------|
| `id` | `string` (UUID) | Assigned at registration |
| `model_name` | `string` | Model serving this connection |
| `started_at_secs` | `u64` | Unix timestamp when registered |
| `is_streaming` | `bool` | `true` for a streaming (SSE) request |
| `num_ctx` | `u64 \| null` | Effective context size, when known |
| `phase` | `"queued" \| "processing_prompt" \| "generating"` | Lifecycle phase |
| `prompt_processed` | `u32 \| null` | Tokens processed so far (from the most recent prompt-progress frame) |
| `prompt_total` | `u32 \| null` | Total prompt tokens |
| `prompt_cached` | `u32 \| null` | Tokens served from the KV cache |
| `prompt_time_ms` | `u64 \| null` | Wall-clock milliseconds elapsed |

#### `slots[]` (`SlotSnapshot`, mirrors llama.cpp's `GET /slots`)

| Field | Type | Description |
|-------|------|-------------|
| `id` | `i64` | Slot index within the running llama-server |
| `id_task` | `i64 \| null` | ID of the task currently occupying this slot |
| `n_ctx` | `u64 \| null` | Context size configured for this slot |
| `is_processing` | `bool` | Whether this slot is actively processing a request |
| `params` | `object \| null` | The sampler settings llama-server parsed for the request in this slot; `null` on an idle slot |
| `n_past` | `u64 \| null` | Legacy tokens-in-KV-cache field (older llama.cpp versions) |
| `cache_tokens` | `u64 \| null` | Alternate legacy field name for the same thing |
| `n_prompt_tokens` | `u64 \| null` | Current-schema field: the whole prompt loaded into this slot, cached prefix included |
| `n_prompt_tokens_processed` | `u64 \| null` | Current-schema field: the prompt tokens run through the model this round, excluding those reused from the cache |
| `n_prompt_tokens_cache` | `u64 \| null` | Current-schema field: the prompt tokens reused from the KV cache this round |
| `next_token.n_decoded` | `u64 \| null` | Current-schema generation-progress field; on a build with Multi-Token Prediction, `next_token` is an array and the first entry is read |
| `tokens_in_use` | `u64 \| null` | The tokens this slot holds, counted by the proxy from the fields above; never read from llama-server's answer |

`/slots`'s JSON shape varies across llama.cpp versions, so the proxy counts
"tokens in use" once and serves it as `tokens_in_use`
(`SlotSnapshot::tokens_in_use()`): the prompt side is
`n_prompt_tokens_processed + n_prompt_tokens_cache` when `_processed` is
present, else `n_prompt_tokens`, plus `next_token.n_decoded`. Only when
neither prompt field is present does it fall back to `n_past` →
`cache_tokens` → `next_token.n_decoded`, `None` if none are present. Context remaining is
`n_ctx.saturating_sub(tokens_in_use())` when both are known.

#### `recent_requests[]` (`ContextSnapshot`)

| Field | Type | Description |
|-------|------|-------------|
| `model_name` | `string` | Model targeted by the request |
| `payload_chars_before` | `usize` | Body size before truncation |
| `payload_chars_after` | `usize` | Body size after truncation |
| `messages_truncated` | `usize` | Number of messages whose content was replaced |
| `was_clamped` | `bool` | `true` when HTTP 400 was returned to the client |
| `images` | `usize` | Images in the request, over every message: counted on the body sent on to the model, and on the body as it arrived for a request refused as longer than the context |
| `image_tokens` | `usize` | The prompt tokens those images were estimated at, which is what the context budget counted them at ([ADR 0015](../../docs/adr/0015-a-model-reads-images-through-its-projector.md)) |
| `prompt_tokens` | `u32` \| `null` | `usage.prompt_tokens` as the upstream reported it, for the whole prompt: text, template and images. Written once the turn's usage is read; `null` until then, and on a turn that ended without one |
| `image_words` | `string` \| `null` | What the images cost, in the words every surface shows: `1 image ~3,600 tokens`, then `1 image ~3,600 tokens · 3,646 prompt tokens` once `prompt_tokens` is written. `null` with no image |
| `recorded_at_secs` | `u64` | Unix timestamp of the observation |
| `dialect_residue` | `bool` | Tool-call markup llama-server left unparsed reached client-visible output. Back-patched once the turn's outcome is known |
| `tool_repaired` | `bool` | This turn's tool call failed schema validation and a re-issue produced a conformant one. Back-patched once the turn's outcome is known |
| `loop_guard_trip` | `"loop"` \| `"stagnation"` \| `null` | The detector that made the loop guard act on this request — forward it with a note, or end the run — or `null` when it did not |
| `loop_guard_ended` | `bool` | The loop guard ended this request's run: the same run tripped again after its note, so the proxy answered with a finished assistant message instead of forwarding ([ADR 0021](../../docs/adr/0021-the-loop-guard-ends-the-loop.md)) |
| `completion_tokens` | `u32` \| `null` | `usage.completion_tokens` as the upstream reported it; `null` when the turn carried no usage |
| `reasoning_chars` | `usize` | Characters of reasoning the turn generated, `0` when none |
| `interventions` | `[{ what: { kind, … }, word }]` | What gglib did to the request, in the order it was done, each with the word every surface shows: `repaired_tool_call`, `trimmed { messages }`, `noted_loop { detector }`, `stopped_loop { detector }`, `refused { reason: { kind: longer_than_context } }`. A repaired tool call is added when the repair lands |
| `tool_calls` | `u32` | Tool calls queued for the client, each counted once however many fragments it streamed in |
| `finish_reason` | `string` \| `null` | The `finish_reason` the turn ended with; `null` when it ended without one |
| `generation_ms` | `u64` \| `null` | Milliseconds between the first and the last generated token (a reasoning, text or tool-call delta) the upstream streamed, timed as each event is read; `null` when it streamed none, and on every non-streaming turn |

The last five are what the turn generated. They are written once the turn is
over, so an entry read while its turn is still streaming shows `null` and `0`.
So does the entry of any turn that ended before an answer was read, for
example a request never forwarded, one whose upstream answered with an error
status, or one whose upstream could not be reached or did not answer in time.

A streamed turn's readings are taken as its events are read. When the client
hangs up they stop where the proxy finds it gone, which after the first
generated token is a send that fails, and `tool_calls` counts only the calls
that were queued for it. A non-streaming turn is read from the body the
client is answered with, which carries no tokens to time.

A turn whose tool call was re-issued ([Tool-call repair](../../docs/tool-call-repair.md))
generated twice. Streamed, `completion_tokens`, `reasoning_chars`,
`finish_reason` and `generation_ms` are the first generation's, and
`tool_calls` counts the calls queued for the client: the re-issue's when it replaced
the original. Non-streaming, all of them describe whichever of the two bodies
the client is answered with.

The underlying ring buffer retains at most 50 entries; `recent_requests`
surfaces the newest 20 of those. `total_requests` grows monotonically
regardless of evictions.

### Consuming the stream

```bash
curl -N http://localhost:8080/v1/gglib/proxy/status/stream
```

- **CLI**: `gglib proxy dashboard [--host HOST] [--port PORT]` — see
  [`gglib-cli`](../gglib-cli/README.md#proxy-dashboard).
- **Web GUI**: Diagnostics › Live (`src/places/diagnostics/live/`), which
  the endpoint place's ⋯ Live numbers and its Activity open —
  a native browser `EventSource` connected directly to the proxy's own
  port, independent of the app's own backend.
