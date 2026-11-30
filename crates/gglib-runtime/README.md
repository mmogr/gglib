# gglib-runtime

<!-- crate-header:start -->
![Tests](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-runtime-tests.json) ![Coverage](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-runtime-coverage.json) ![LOC](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-runtime-loc.json) ![Complexity](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-runtime-complexity.json)

Layer: **infrastructure** · [workspace diagram](../README.md#architecture-overview)
<!-- crate-header:end -->

Process management and system probes for gglib — manages llama.cpp server instances and proxy routing.

Every llama-server on the machine is owned here. This crate decides what gets
loaded and when (admission over a bounded resident set), what flags each model
launches with, and narrates those decisions at startup — the work that makes
the runtime feel smarter than llama.cpp on its own.

## Architecture

This crate is in the **Infrastructure Layer** — it manages external processes and provides system information.

## Internal Structure

```text
┌───────────────────────────────────────────────────────────────────────────────────────┐
│                              gglib-runtime                                            │
├───────────────────────────────────────────────────────────────────────────────────────┤
│                                                                                       │
│  ┌───────────────┐     ┌───────────────┐     ┌───────────────┐     ┌───────────────┐  │
│  │  ports_impl/  │     │    process/   │     │     llama/    │     │binary_install/│  │
│  │   Port trait  │ ──► │   Lifecycle   │ ──► │   llama.cpp   │ ──► │ Pinned GitHub │  │
│  │     impls     │     │   management  │     │ install, args │     │    release    │  │
│  └───────────────┘     └───────────────┘     └───────────────┘     └───────────────┘  │
│                                                                                       │
│  ┌───────────────┐     ┌───────────────┐     ┌───────────────┐     ┌───────────────┐  │
│  │     proxy/    │     │    system/    │     │      sd/      │     │   engine.rs   │  │
│  │     Proxy     │     │  GPU, memory  │     │   sd-server   │ ──► │ Install vs pin│  │
│  │   supervisor  │     │     probes    │     │install, launch│     │   & removal   │  │
│  └───────────────┘     └───────────────┘     └───────────────┘     └───────────────┘  │
│                                                                                       │
│  ┌───────────────┐     ┌───────────────┐     ┌───────────────┐     ┌───────────────┐  │
│  │   health.rs   │     │    pidfile/   │     │   command.rs  │     │ server_config │  │
│  │  Health-check │     │   PID files   │     │  Cmd builder  │     │  Launch args  │  │
│  │  HTTP client  │     │               │     │               │     │               │  │
│  └───────────────┘     └───────────────┘     └───────────────┘     └───────────────┘  │
│                                                                                       │
│  ┌───────────────┐                                                                    │
│  │   compose.rs  │                                                                    │
│  │   Agent loop  │                                                                    │
│  │  composition  │                                                                    │
│  └───────────────┘                                                                    │
│                                                                                       │
└───────────────────────────────────────────────────────────────────────────────────────┘
                                          │
                                depends on
                                          ▼
              ┌────────────────────────────────────────────────────┐
              │ gglib-core (port traits) · gglib-agent · gglib-mcp │
              │ gglib-proxy                                        │
              └────────────────────────────────────────────────────┘
```

**Module Descriptions:**
- **`command.rs`** — Command builder for llama processes
- **`engine_env.rs`** — The one constructor of an engine's command, for the launches, the version probes, `llama-bench` and the contract recorder: an engine is not given the variables of gglib's own environment it would take an option from, and a launch logs their names
- **`health_monitor.rs`** — Continuous health monitoring for processes
- **`health.rs`** — The loopback HTTP client the health checks in `process/` use
- **`compose.rs`** — Agent loop composition root (wires LLM adapter + tool executors)
- **`launch_narration.rs`** — Human-readable account of how a launch was configured, with the fit its context was sized by
- **`server_config.rs`** / **`unified_server_config.rs`** — Launch argument resolution
- **`pidfile/`** — PID file writing and cleanup for spawned servers
- **`binary_install/`** — Installing a server binary from a pinned GitHub release, for any product, and the source checkout a build starts from
- **`engine.rs`** — The questions asked of llama.cpp and stable-diffusion.cpp alike, by their `RuntimeKind`: where an install stands against its pin, whether its binary works (`engine_check.rs`, which the statuses and an install's Verify phase ask, which asks a binary Linux calls busy again for up to two seconds, since a just-written server can be held open by a program another thread is starting, and which refuses a load of a binary it last found not working, after asking it again), what gglib can do about one that does not (`engine_repair.rs`: a `Fix` with its words; its child `engine_vc_runtime.rs` is the one place that knows Microsoft's Visual C++ Redistributable: whether it is installed, missing or damaged (`engine_vc_state.rs`), and, on a person's request, its installer downloaded over HTTPS with a size cap (`engine_vc_download.rs`) into a file and folder made for it, held while it is checked to be what was downloaded, Microsoft-signed under one of Microsoft's two pinned roots and the x64 runtime at 14.30 or later (`engine_vc_signature.rs`), and while it runs, in a task of its own that one install at a time holds), and removing what an install put there
- **`llama/`** — llama.cpp at the pin: installing it (a download or a source build), detecting the GPU backend, and checking the binaries
- **`proxy/`** — Proxy supervisor and routing logic
- **`sd/`** — stable-diffusion.cpp's `sd-server`: install, status, its command line and its launch
- **`process/`** — Generic process lifecycle (start, stop, signal)
- **`system/`** — System probes (GPU detection, memory info), and the host name and free-disk readers the proxy is served with
- **`ports_impl/`** — Port trait implementations for runtime

## Features

- **Server Management** — Start/stop llama-server with automatic port allocation
- **`OpenAI` Proxy** — Transparent proxy that routes to appropriate model instances
- **Auto Model Swap** — Proxy automatically loads/unloads models based on requests
- **Pinned Mode** — `ProcessManager::set_pin` restricts the resident set to exactly one model and refuses all others, backing `gglib serve`
- **Admission & Startup Coordination** — concurrent requests during a model's launch wait in the admission queue and are served when the launch completes, rather than failing immediately.
- **Health Monitoring** — Polls server health endpoints for readiness
- **GPU Detection** — Detects available GPUs and VRAM for context sizing
- **Reasoning Model Support** — Streaming of thinking/reasoning phases
- **MTP Speculative Decoding** — Auto-enabled for models with the `"mtp"` tag via the canonical `build_server_config` builder
- **Image Input** — A model linked to a projector is launched with `--mmproj <projector>`. A changed link recycles the model's running server the next time the model is admitted (a request through the proxy, or a start). The completion adapter turns the image ids a message names into `image_url` data URLs just before a request is sent.

## Config: one translator, fed by an optional cascade

Every launch surface — the CLI, the proxy, both GUIs — ultimately calls
`build_server_config`, which is what guarantees a given model receives
identical llama-server arguments regardless of what started it. Capability
detection lives in exactly one place; adding a resolver there reaches every
surface automatically.

A caller juggling explicit overrides, curated model defaults and global
defaults resolves them first with `UnifiedServerConfig::resolved_options()`,
then hands the flattened result to `build_server_config` alongside the
model's identity and tags:

```rust,ignore
use gglib_runtime::{UnifiedServerConfig, GlobalDefaults, build_server_config};
use gglib_core::server_config::ServerConfigOptions;

let opts = UnifiedServerConfig {
    explicit: ServerConfigOptions { mlock: Some(true), ..Default::default() },
    globals: GlobalDefaults::default(),
}
.resolved_options();

let config = build_server_config(model.id, model.name.clone(), model.file_path.clone(), base_port, &model.tags, opts);
```

### The translator directly

Callers that have already flattened their options can reach
`build_server_config` on its own:

```rust,ignore
use gglib_runtime::{build_server_config, ServerConfigOptions};

// Fully tag-driven — capabilities auto-detected from model metadata:
let config = build_server_config(
    model_id,
    model_name,
    model_path,
    base_port,
    &model.tags,
    ServerConfigOptions::default(),
);

// With caller overrides (e.g. explicit context size from a GUI request):
let config = build_server_config(
    model_id,
    model_name,
    model_path,
    base_port,
    &model.tags,
    ServerConfigOptions {
        context_size: Some(8192),
        mtp_draft_n_max: Some(0), // explicitly disable MTP
        ..Default::default()
    },
);
```

### Capability detection precedence

| Feature | Explicit override wins over… | Tag-based default |
|---------|------------------------------|-------------------|
| Jinja templates | `opts.jinja = Some(true)` → `--jinja`, `Some(false)` → `--no-jinja` | `"agent"` tag → `--jinja`; otherwise **no flag**, leaving llama-server's own default (jinja on) |
| Reasoning format | `opts.reasoning_format = Some(…)` | model tags |
| MTP speculative decoding | `opts.mtp_draft_n_max = Some(0)` (off) or `Some(n)` (on) | `"mtp"` tag → `n=2, p_min=0.75` |

The jinja row is the one where gglib's silence is not a "no". llama-server
initialises `use_jinja = true` and the server example never clears it, so a
launch that emits no flag runs *with* jinja, unless a `config.ini` of
llama.cpp's own turns it off. That is why the flag is emitted in
both directions: `--no-jinja` is the only thing gglib can send that turns jinja
off, and nothing tag-derived reaches it — taking tool-call templating and
template kwargs away from every non-agent model is a choice only the user gets
to make.

### Context size resolution

The `resolve_context_size()` function implements a strict 5-level fallback chain
for determining the context window passed to llama-server:

```text
1. Runtime request / CLI flag (opts.context_size)
2. Per-model server_defaults (opts.model_server_ctx, from DB column server_defaults)
3. Global app setting (opts.global_default_ctx) — only when the user set one
4. Fitted to this machine (opts.fitted_ctx)
5. Hardcoded DEFAULT_CONTEXT_SIZE = 4096
```

Each level fills in only if the previous levels are `None`. This ensures per-model
overrides (`server_defaults.context_length`) take precedence over global settings,
while still allowing runtime flags to win when explicitly provided.

Level 4 is computed by `gglib_core::domain::fit_context` from the model's trained
context, its weights, its KV shape and the device's capacity less what other
models already hold. It refuses — yielding level 5 — whenever any of that is
unknown, and `GGLIB_DISABLE_CONTEXT_FIT` turns it off entirely.

Level 3 carries `None` all the way from `Settings` rather than being resolved
early. That matters: pre-resolving it turned "the user set nothing" into "the
user set 4096", which made levels 4 and 5 unreachable.

## Usage

```rust,ignore
use gglib_runtime::{GuiProcessCore, RuntimeBinaries, SpawnConfig};
use gglib_core::ports::ServerConfig;

// Create a process core, given a base port to allocate from and the binary
// each runtime is started with
let mut core = GuiProcessCore::new(
    8080,
    RuntimeBinaries {
        llama: "/path/to/llama-server".into(),
        sd: "/path/to/sd-server".into(),
    },
);

// Start a server for a model; the allocated port and the pid come back
let (port, pid) = core.spawn(SpawnConfig::Llama(
    ServerConfig::new(1, "llama-3.2".to_string(), "/path/to/model.gguf".into(), 8080)
        .with_context_size(4096),
))?;

// Stop the server, by model id
core.kill(1).await?;
```

## Design Decisions

1. **Process Isolation** — Each llama-server runs as a separate process
2. **Graceful Shutdown** — Sends SIGTERM before SIGKILL with bounded timeout (guards against D-state hang)
3. **Port Management** — Auto-allocates ports to avoid conflicts
4. **Proxy Architecture** — Single proxy endpoint routes to multiple backends
