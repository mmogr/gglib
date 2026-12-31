# gglib-app-services

<!-- crate-header:start -->
![Tests](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-app-services-tests.json) ![Coverage](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-app-services-coverage.json) ![LOC](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-app-services-loc.json) ![Complexity](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-app-services-complexity.json)

Layer: **facade** · [workspace diagram](../README.md#architecture-overview)
<!-- crate-header:end -->

Backend facade for gglib's surfaces: `gglib-axum` builds the daemon's API on
it, and `gglib-cli` and the desktop app in `src-tauri` depend on it as well.

One implementation behind both GUIs, so the desktop app and the web UI cannot
drift apart: a capability added here appears on both at once, and both drive the
same shared runtime rather than competing for the GPU.

## Architecture

This crate is a **Shared Facade** — sitting between adapters and infrastructure, providing a unified orchestration layer.

## Internal Structure

```text
┌─────────────────────────────────────────────────────────────────────────────────────┐
│                                 gglib-app-services                                  │
├─────────────────────────────────────────────────────────────────────────────────────┤
│                                                                                     │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐                 │
│  │  downloads  │  │    models   │  │   servers   │  │   settings  │                 │
│  │ DownloadOps │  │   ModelOps  │  │  ServerOps  │  │ SettingsOps │                 │
│  └─────────────┘  └─────────────┘  └─────────────┘  └─────────────┘                 │
│                                                                                     │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐                 │
│  │    error    │  │    types    │  │     mcp     │  │    proxy    │                 │
│  │   GuiError  │  │ Shared DTOs │  │    McpOps   │  │   ProxyOps  │                 │
│  └─────────────┘  └─────────────┘  └─────────────┘  └─────────────┘                 │
│                                                                                     │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐                 │
│  │    setup    │  │  benchmark  │  │    remote   │  │     runs    │                 │
│  │   SetupOps  │  │ BenchmarkOps│  │  RemoteOps  │  │ RunRegistry │                 │
│  └─────────────┘  └─────────────┘  └─────────────┘  └─────────────┘                 │
│                                                                                     │
│  ┌─────────────┐                                                                    │
│  │service_graph│                                                                    │
│  │ AppServices │                                                                    │
│  └─────────────┘                                                                    │
│                                                                                     │
└─────────────────────────────────────────────────────────────────────────────────────┘
```

**Module Descriptions:**
- **`benchmark/`** — `BenchmarkOps`: the compare, perf, tune and agentic benchmark runs, called by the daemon's benchmark routes
- **`downloads.rs`** — `DownloadOps` download queue and progress operations, and `search_hf_models`, the Hub search the browser runs through `DownloadOps`, which `gglib model search` and `browse` call over the bootstrapped Hub client as `search_hf_hits`, each hit with the paths of the files its answer names
- **`hf_count.rs`** — A repository's parameter count as the browser's summary shows it: the count a search gives (`sized_parameters_b`), else the head of its largest weights', each only when those weights could hold it
- **`hf_quantizations.rs`** — A repository's quantizations as the `HuggingFace` browser shows them, each with the projector its download fetches
- **`hub_chats.rs`** — `HubChats`, the hub's chats as a paired device reads them, with each chat's live run
- **`error.rs`** — `GuiError` semantic error type for all app-service operations, and what a core error becomes in it (`From<CoreError>`): a refused input is a validation failure, a missing row is not found, a duplicate is a conflict, and only a failure of the store is internal; a download's errors and the Hub's are answered by their class (`gglib_core::download::ErrorClass`)
- **`mcp.rs`** — `McpOps` MCP server configuration and management
- **`models.rs`** — `ModelOps` model CRUD and listing operations, and `refuse_if_served`, the one rule that refuses a removal or an upgrade of a model a llama-server is serving
- **`models_projector.rs`** — The projector link on `ModelOps`: an update's `projector_path` applied through `ModelService::set_projector`, and the choices the inspector's picker offers
- **`models_upgrade.rs`** — The update check on `ModelOps` (`check_update`, the one door `gglib model check-updates`, `gglib model upgrade` and `GET /api/models/{id}/updates` use), and the update itself, `queue_upgrade`: refused for a model being served or not from the Hub, else queued on the download manager by the model's id, whose files on disk the download checks
- **`naming.rs`** — What a chat is called once its reply ends: `Namer`, which asks the endpoint a run's turns went through for a title (`POST /v1/gglib/titles`), and `name_chat`, the one rule for when a chat is named: while it has no title, at each reply that ends well; from its second question, an answer of no title calls it by the start of its first, and an endpoint that gives no answer settles nothing
- **`remote/`** — `RemoteOps`: the remote tunnel, both sides (ADR 0012): enabling it, joining another machine, and the devices paired with this one
- **`runs/`** — `RunRegistry`: a run, one reply the daemon owns from start to end, held in memory and served through `RunsPort`
- **`proxy.rs`** — `ProxyOps` OpenAI-compatible proxy lifecycle management; the one place `proxy_started` and `proxy_stopped` are said, by the start that turns the endpoint on and the stop that turns it off, whoever asked
- **`proxy_switch.rs`** — what a running endpoint was started as, how a start that finds it on differs (`EndpointChange`, in words: what runs and what switching does) and what a start did (`StartOutcome`); `ProxyOps::start_as` (`proxy_start_as.rs`) starts the endpoint, finds it as asked, or switches it as one operation with `replace`, putting back what ran when the new start is refused
- **`proxy_refusal.rs`** — why the endpoint is off when a start could not bind it, in one sentence built here: a taken port, and whether another gglib service or another program holds it, or the address and the system's reason for any other refused bind; `ProxyOps::refused` keeps it until a start binds, the status carries it, and the refusal of the start that could not bind says it word for word
- **`proxy_or_off.rs`** — `ProxyOps::ensure_running_or_off`, the endpoint brought up for a model load, which goes on without it: a port another program holds is `Endpoint::Off` with the status's sentence, any other failure still an error
- **`proxy_door.rs`** — `ProxyOps::door`, this machine's endpoint as a `Door`: its root where a client here reaches it and the key its bearer policy demands now, or `DoorClosed` when it is off; a paired machine's door comes from `remote/`
- **`residency_events.rs`** — `ResidencyEvents`, the daemon's `ResidencyObserver`: `server_started` and `server_stopped` for every load and unload, whoever caused it, and the health watch between them
- **`launch_explain.rs`** — `LaunchExplanationDto`, what `gglib model explain` prints and `GET /api/models/{id}/explain` serves: the launch the runtime plans, and the sampling
- **`servers.rs`** — `ServerOps` model server lifecycle management (a load brings the endpoint up with the model, and goes on with it off when another program holds its port, its answer's `endpoint_off` saying why; a stop names the model, in whichever slot it sits; the load and the unload are announced by the runtime, not here)
- **`service_graph.rs`** — `build_service_graph`, which builds the ops types and the run registry once over one shared runtime and hands them back as `AppServices`
- **`settings.rs`** — `SettingsOps` application settings persistence
- **`setup.rs`** — `SetupOps` first-run setup and dependency checking; `setup_engines.rs` adds either engine's status (`EngineStatus`, with its `fix`) and install, and `SetupOps::repair`, which installs the Visual C++ runtime a status offers; `SetupOps::uninstall` removes either engine
- **`transcript.rs`** — What a turn writes to its conversation, for the daemon's agent runs and the CLI's chat alike: `save_user`, the user's message when the turn starts, and `save_reply`, the reply when it ends, whatever the end, rebuilt from the events the turn logged (`FrameTimes` holds when), each named for the model that made it (`MadeBy`); `remember_thinking`, the Thinking choice a turn said, remembered on the conversation; and `remember_folder`, the folder a run from this machine's page said, remembered the same way
- **`types.rs`** — Shared DTOs and type definitions for the service layer. Includes `UpdateModelRequest` (in `types_model_update.rs`), the request the inspector sends and `gglib model update` builds; its `apply_to` is what `ModelOps::update` writes it onto a model's row with. An omitted field is a no-op, and an empty `inference_defaults` returns the model to inheriting. It has triple-Option semantics for `server_defaults`: `Some(Some(cfg))` sets per-model server config, `Some(None)` clears it, and `None` (field omitted) is a no-op. `projector_path` has the same three states: a path links the model to that projector, `null` unlinks it, and an omitted key leaves the link alone.

## Design Principles

1. **No Adapter Dependencies** — Must not depend on tauri, axum, tower, etc.
2. **Pure Orchestration** — All deps injected via per-domain `*Deps` structs
3. **Trait-Based Injection** — Uses port traits, not concrete impls
4. **Semantic Errors** — Returns `GuiError`, adapters map to their error types
5. **Feature Parity** — Ensures desktop and web UIs have identical capabilities

## Usage

Adapters do not assemble the ops graph by hand — `build_service_graph`
does it once for both, enforcing the shared-`ProcessManager` ordering that
puts every llama-server on the machine behind one admission queue:

```rust,ignore
use gglib_app_services::{AppServices, ServiceGraphParams, build_service_graph};

let AppServices { models, servers, proxy, .. } =
    build_service_graph(ServiceGraphParams {
        core,
        repos,
        runner,
        // … adapter-supplied emitter, event sink and repositories …
        base_port: None, // defer to Settings.llama_base_port
        llama_server_path,
    })
    .await?;
```

Individual ops can still be constructed directly when only one is needed:

```rust
use gglib_app_services::{ModelOps, ModelDeps};
use std::sync::Arc;

# fn example(
#     core: Arc<gglib_core::services::AppCore>,
#     runtime: Arc<dyn gglib_core::ports::ModelRuntimePort>,
#     gguf_parser: Arc<dyn gglib_core::ports::GgufParserPort>,
# ) {
let model_ops = ModelOps::new(ModelDeps {
    core: core.clone(),
    runtime: runtime.clone(),
    gguf_parser,
    // Library changes are broadcast so other clients see them. A one-shot
    // process with nobody listening passes `NoopEmitter::new()`.
    emitter: Arc::new(gglib_core::ports::NoopEmitter::new()),
});

// Use ops asynchronously in handlers
// let models = model_ops.list_with_query(ModelListQuery::default()).await?;
# }
```

## Testing

Each ops module has a `#[cfg(test)] mod tests`, inline or in a sibling `*_tests.rs` file.  Tests run against an
in-memory `SQLite` database provisioned by `gglib_db::setup_test_database()` and
`CoreFactory::build_repos()`, under an `AppCore::bare()`.  All external dependencies are replaced by
handwritten mock structs in `src/test_support.rs` (no external mocking framework).

| Module | Tests |
|--------|-------|
| `downloads.rs` | 14 — queue snapshot, a queued download's id, cancel (by id, not found), remove, reorder, cancel-all; and the Hub search: what it asks for, chat models by default, the browser's search, a repository by its id, a refused search |
| `hf_count.rs` | 5 — a count the Hub read from a draft gives way to the names, or to the model's header when names state none, a count the files can hold is the Hub's with no head read, none when no header tells or it misreads, and the Hub's kept with no weights to judge by |
| `models.rs` | 33 — list empty, get not-found, add+list, a file already in the library, a forced re-download, a sibling shard refused, missing file, remove not-found, the broadcasts on add, update, remove, tag and retag (and none on a blocked remove or a retag that changes nothing), the parameter count, a removal blocked or forced through the shared runtime, one running check per listing, tags, server defaults, and `explain`: the sampling, the launch as the runtime plans it, and no line for an engine not installed |
| `settings.rs` | 24 — get defaults, profiles through the API (round trip, an unrelated update, an invalid one, the templates, camel case), memory threshold (Some/None), nulls in an update, the models directory: saved and read back, its default, a refused path; and the drawing settings |
| `mcp.rs` | 18 — list empty, add+list, remove, a taken name on add and on rename, a server named `builtin`, servers already sharing a name, a failed test, a test of a missing server, a server opened to devices; and environment values, never answered with a value |
| `setup.rs` | 4 — smoke test (get_status returns Ok), the memory floor and the directory and memory shapes the status shares with the settings routes, and where llama stands |
| `servers.rs` | 22 — list empty + stop not-found + stop-all no-op, and what a spawn or runtime failure maps to (the install hint, its own reason, not found, an image model); and in `servers_events_tests.rs` a refused start and a refused stop each send `server_error`, a start and a stop the runtime performs send nothing from here but the endpoint coming on, the image model's stop by id, and a stop that finds the model gone; and in `servers_proxy_events_tests.rs` the endpoint a model start brings up says `proxy_started` once, each stop and start after says so once, and the endpoint's own start says the same; and in `servers_port_taken_tests.rs` a load whose endpoint's port is held loads the model and answers the status's sentence, and one with the endpoint on answers no `endpoint_off` |
| `residency_events.rs` | 6 — a load sends `server_started` with id, name and port; an unload sends `server_stopped` by the name it was loaded with; an unload never loaded sends nothing; a model loaded twice keeps one watch and ends the other; an image model is watched as sd-server until its unload; a check in flight at the unload sends nothing after `server_stopped` |
| `setup_engines.rs` | 24 — each engine's status from its parts (CPU warning, no download, the record, either engine's check failing, a source build, wire shape with its kind), its fix (the Visual C++ runtime with its words, a reinstall only where it downloads, none for a working engine), the repair route making only the runtime's install, the running image model, the model running on each engine, removal refused while one runs and not for a chat model, the removal itself refused with nothing removed (either engine), an install refused while a model runs on its engine, an install over a source build left to the terminal, an install whose engine is there but cannot run ended as installed (the status says why), and a genuine failure still the install's |
| `proxy.rs` | 3 — the saved proxy port, a port another process holds, and a started proxy serving the runs it was handed |
| `proxy_switch.rs` | 8 — the same endpoint asked again is no change, a pin that moves is said with its models, the same model with other launch options is a change, each flag that differs is named and a key only as different, a pin with a flag is one sentence, every part of the endpoint is compared both ways, hosts compare as a set and keys as demanded, and a new port or address moves the endpoint; and in `proxy_start_as_tests.rs` 7 — the same endpoint asks nothing and says nothing, a different start without `replace` leaves it alone, a replacement says stopped then started once each, a refused replacement puts the endpoint back and says so, one that cannot put it back says it is off with no pin held, a switch whose stop times out still switches, and switches at once are one after the other |
| `proxy_refusal.rs` | 5 — a port another program holds is said with its number until a start binds, one another gglib service holds is named as gglib's, a refused bind is said (`proxy_stopped`) so the status is read again, the start's refusal is the status's sentence word for word, and an address this machine cannot open is said with the system's reason and blames no other program |
| `proxy_door.rs` | 5 — off is `DoorClosed::Off`; a wildcard bind is dialled on loopback with the key it minted; a concrete bind is dialled where it is; a key stored after an open start is carried; and after a rotation the door's key is the one the endpoint admits |
