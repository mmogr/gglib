# Contributing to gglib

This document is the definitive engineering guide to how the project's own changes are made and checked. For what gglib accepts from others, see [Outside contributions](#outside-contributions).

---

## Table of Contents

1. [Outside contributions](#outside-contributions)
2. [Core Philosophy](#core-philosophy)
3. [Architecture Overview](#architecture-overview)
4. [GUI Parity Principle](#gui-parity-principle)
5. [UI Conventions](#ui-conventions)
6. [Model Architecture Registry](#model-architecture-registry)
7. [Concurrency Model](#concurrency-model)
8. [Subprocess Invocation](#subprocess-invocation)
9. [Crate Boundaries](#crate-boundaries)
10. [Documentation Standards](#documentation-standards)
11. [Architecture Decision Records](#architecture-decision-records)
12. [Badges Pipeline](#badges-pipeline)
13. [Development Workflow](#development-workflow)
14. [CI Pipeline](#ci-pipeline)
15. [Issue & PR Labeling](#issue--pr-labeling)
16. [Pull Request Checklist](#pull-request-checklist)

---

## Outside contributions

Code from outside contributors is not accepted yet. Issues, bug reports and ideas are welcome through the [issue tracker](https://github.com/mmogr/gglib/issues). The reason: the README's [License](README.md#license) section says a separate commercial license may be offered, and there is no contributor agreement that would let outside code be covered by one.

---

## Core Philosophy

**Files follow concepts.** A file holds one thing, whole: a type with its behaviour, one responsibility, a module's tests. Where a piece of code lives should say what it is, so that the structure itself can be read. Split a file at a real seam, where it has taken on a second job or grown a type with a life of its own, and never to make it shorter. Functions should do one thing.

**DRY without ceremony.** When the same logic appears twice, extract it. When extraction requires a new abstraction, make sure that abstraction earns its existence — it should simplify the call sites, not complicate them.

**No backwards compatibility obligation.** If an existing signature, struct layout, or module boundary is in the way of a cleaner design, refactor it. Callers are in the same workspace; update them. Crate APIs carry no contract; only the surfaces on [the promise page](docs/compatibility.md) do.

**Minimum viable surface area.** Do not add configuration knobs, trait objects, or generic parameters for hypothetical future requirements. The right abstraction is the one that solves the problem at hand with the fewest moving parts.

### File size

A file holds one concept and is split along a real seam, never to reach a line count. A module's tests in `x_tests.rs` beside it are the house layout. For Rust functions, clippy's `too_many_lines` and `cognitive_complexity` fail one that is too long or branches too much, and an exception is an `#[expect(clippy::too_many_lines, reason = "…")]` on that function, recorded in `scripts/lint-allow-baseline.txt` by `./scripts/check_lint_inheritance.sh --update`.

---

## Architecture Overview

The workspace is organized into layers, and no crate depends on a layer above its own. [`crates/README.md`](crates/README.md#architecture-overview) has the layer diagram and the crate catalog, and [Crate Boundaries](#crate-boundaries) has the dependency rules. What that diagram calls the adapter layer, this document calls the *surfaces*: the CLI, the daemon's HTTP API and the desktop app.

**Surface crates** (`gglib-cli`, `gglib-axum`, and `src-tauri` for the desktop app) adapt the shared backend to their output medium. They contain no business logic. Any feature added to one surface must be achievable on all three; how quickly the other surfaces must follow depends on the capability's tier — see the [GUI Parity Principle](#gui-parity-principle).

---

## GUI Parity Principle

Parity is tiered. Every capability must remain *achievable* on all three surfaces (the shared backend guarantees that), but when the other surfaces ship depends on what kind of capability it is:

- **Tier 1 — runtime behaviour.** Anything that changes what the proxy or runtime *does*: request handling, model lifecycle, launch flags, admission, security posture. A Tier 1 capability must be reachable through all three surfaces, and all three ship in the same PR.
- **Tier 2 — management and inspection.** Operator conveniences for looking at or arranging things (e.g. `gglib model explain`, `gglib up`, documentation). These may land CLI-first, provided the PR says so and links a tracked issue for the surface gap — parity debt must be explicit, never silent.

State the tier in the PR description (recent PRs also carry it in the commit message). When in doubt, treat it as Tier 1.

The event-channel pattern below is what makes Tier 1 parity cheap — use it for any long-running operation regardless of tier. Downloads, builds, agent loops, and model management all follow the same pattern:

1. **Core logic in a runtime or domain crate** — emits typed events over a `tokio::sync::mpsc::Sender<T>` channel. It has no knowledge of the terminal, HTTP, or Tauri.
2. **Surface adapters consume the channel** — the CLI renders events as an `indicatif` progress bar; the Axum layer streams them as SSE, which the desktop app's WebView reads as the browser does.

Concrete examples of established patterns:

| Domain | Event type | CLI consumer | Axum consumer | Tauri consumer |
|---|---|---|---|---|
| Agent loop | `AgentEvent` | spinner + streaming print, read from the run's frames | SSE at `GET /api/runs/{id}/events`, a run started by `PUT /api/runs/{id}?kind=agent` | same SSE stream — no Tauri event |
| llama install | `LlamaProgressEvent` | spinner + progress bar via `render_install_events` | SSE at `POST /api/config/system/engines/llama/install` | same SSE stream — no Tauri event |
| image runtime install | `LlamaProgressEvent` (the same events, the download phase labelled by `InstallPhase::label_for`) | spinner + progress bar via `render_install_events` (`gglib config sd install`) | SSE at `POST /api/config/system/engines/stable_diffusion/install`, the same event names | same SSE stream — no Tauri event |
| llama build | `BuildEvent` | spinner + progress bar via `render_build_events`, for an install and an update alike, and for stable-diffusion.cpp's build | none: a source build is the command line's, and the daemon installs downloads | none |

Every row is a claim about code that exists. The `llama install` row was not
one for a long time: the event type was declared private inside `gglib-axum`,
the runtime took a `Box<dyn Fn(u64, u64)>` that could not express a phase, and
the CLI consumer named here had never been written. Three surfaces each
invented their own statuses on top of two byte counts, which is what a missing
event type costs. Check a row before you copy it as precedent.

When adding a new long-running operation:

- Define the event enum in the relevant runtime or domain crate.
- The function signature takes `tx: tokio::sync::mpsc::Sender<YourEvent>` as a parameter.
- Wire the CLI adapter in its own function. Wire the Axum handler, which the desktop app's WebView calls as the browser does: a new operation gets no Tauri command, as the paragraph below says.
- Tier 1: all three ship in the same PR. Tier 2: the CLI ships now and the remaining surfaces are tracked in a linked issue.

**Tauri commands are OS integration only.** Product features are served over HTTP (Axum). The CI enforces that `#[tauri::command]` functions live only in a small set of approved files (`util.rs`, `app_logs.rs`). A new product feature does not get a Tauri command — it gets an Axum route that the WebView calls over HTTP, just like the browser-based UI does.

**Frontend transport is unified.** The frontend client modules must not branch on the platform. If you find yourself writing `if (isDesktop()) { invoke(...) } else { fetch(...) }` in a service module, that is an architectural violation. `services/platform/` is where that distinction is absorbed: `detect.ts` is the one module that asks whether this is the desktop app, as `isDesktop()`, and its sibling modules that reach for OS APIs carry a `TRANSPORT_EXCEPTION:` comment saying why.

---

## UI Conventions

The design system already exists — use it rather than reinventing it inline. [`src/styles/README.md`](src/styles/README.md) holds its contracts in full: the tokens, the platform boundary, what ESLint enforces and the design language.

- **Icons: `lucide-react` only, via `<Icon icon={...} />`** (`src/components/ui/Icon.tsx`). No emoji or unicode dingbats (`👈 🔽 🔍 ⚡ ✓ ✗ ▶ ▼`, etc.) anywhere in JSX or string literals — they render as full-colour, double-width glyphs that clash with lucide's thin monochrome strokes and can't inherit `currentColor`. This is enforced by an ESLint `no-restricted-syntax` rule (see `eslint.config.js`); it is not a style preference you can opt out of.
- **Buttons: the `Button` primitive** (`src/components/ui/Button.tsx`), not raw `<button>`. It encodes a 4-level hierarchy — `primary` (one CTA per surface) → `secondary` (default action) → `outline` (emphasis without fill) → `ghost` (minimal) — plus `danger` and `dangerGhost` for destructive actions and a `link` variant for inline text actions. ESLint rejects a raw `<button>` in `src/components` and `src/pages` outside the primitive layer (`ui/` and `primitives/`).
- **Colour is semantic, never decorative.** `primary` = action, `success` = running/healthy, `warning` = degraded, `danger` = destructive/failure. A fact about a model (its quantization, its parameter count, its throughput) is not a state and should not borrow a state colour. An idle/stopped state is not a failure — it gets `--color-offline` (GUI) or `style::MUTED` (CLI), not danger red.
- **Spacing and radius come from the token scale** (`--spacing-*`, `--radius-*` in `src/styles/base/variables.css`, bridged into Tailwind's `p-xs/sm/md/base/lg/xl`, `rounded-sm/base/md/lg/xl`), not raw Tailwind numerics (`p-2`, `rounded-[6px]`) or arbitrary bracket values, except where a value is genuinely one-off (e.g. matching an icon's exact pixel size).
- **Reach for the existing primitives** (`src/components/primitives/`: `Row`, `Stack`, `Label`, `EmptyState`, `Skeleton`, `Readout`, `Sparkline`) before writing a bespoke `flex` wrapper or empty-state block by hand.
- **A component file holds one responsibility.** When a component takes on a second one, extract by responsibility (see `src/places/settings/` for the pattern: a thin route plus one small, named component per section and per kind of field), not by splitting arbitrarily in half.

---

## Model Architecture Registry

The proxy uses a two-layer system to decide how to preprocess requests before they reach llama-server:

| Layer | Location | When |
|---|---|---|
| Chat template analysis | `gglib-core::domain::capabilities::infer_from_chat_template` | At model import — reads `tokenizer.chat_template` from the GGUF |
| Architecture registry | `gglib-core::domain::capabilities::capabilities_from_architecture` | At model import — reads `general.architecture` as a backstop |

The result of both layers is **OR-combined** and stored in the database as `Model.capabilities`.  The proxy reads this value once per request — there is no second inference pass at forward time.

### Template analysis — positive vs. negative system-role signals

`infer_from_chat_template` uses two priority tiers for the `SUPPORTS_SYSTEM_ROLE` flag:

| Priority | Pattern | Meaning |
|---|---|---|
| **1 — positive** | `[SYSTEM_PROMPT]` in template | Mistral v7: system role handled natively |
| **1 — positive** | `[AVAILABLE_TOOLS]` in template | Mistral v3/v3-tekken: system prepended inline |
| **2 — negative** | `"Only user, assistant and tool roles…"` | Old Mistral v1/v2: system role rejected |
| **2 — negative** | `"got system"` / `"Raise exception for unsupported roles"` | Other strict models |
| **default** | No signal | System role assumed supported |

Positive evidence wins: if a template contains `[SYSTEM_PROMPT]` **and** a generic error-raise, the positive signal takes precedence and `SUPPORTS_SYSTEM_ROLE` is set.

### Known architecture registry

| `general.architecture` | Models | Flags |
|---|---|---|
| `"mistral"` | Mistral v1/v2 | `REQUIRES_STRICT_TURNS` |
| `"mistral3"` | Devstral, Ministral, Mistral Small 3 | `REQUIRES_STRICT_TURNS \| SUPPORTS_SYSTEM_ROLE` |

### Adding a new architecture (request side)

1. **Add an arm** to `capabilities_from_architecture()` in `crates/gglib-core/src/domain/capabilities.rs`:

   ```rust
   "myarch" => ModelCapabilities::REQUIRES_STRICT_TURNS,
   ```

2. **Add a unit test** in the same file:

   ```rust
   #[test]
   fn myarch_requires_strict_turns() {
       let caps = capabilities_from_architecture(Some("myarch"));
       assert!(caps.contains(ModelCapabilities::REQUIRES_STRICT_TURNS));
   }
   ```

3. **Fix any already-imported models** by overriding their flags directly:

   ```bash
   gglib model capabilities <id> --set requires-strict-turns
   ```

### The response side

Nothing to add. gglib does not parse a model's tool calls or reasoning;
llama-server does. Markup llama-server leaves in the text reaches the client
as text, where the proxy's drift alarm
(`crates/gglib-core/src/normalize/residue.rs`) counts it.

### Capability overrides

Users can view and override capability flags at any time via:

- **CLI**: `gglib model capabilities <id> [--set FLAG] [--unset FLAG]`
- **API**: `PATCH /api/models/{id}/capabilities` with JSON body `{ "requiresStrictTurns": true }`

Both surfaces call the same `ModelOps::set_capabilities()` method in `gglib-app-services` — no business logic lives in the surface crates.

---

## Concurrency Model

The codebase uses Tokio for the async runtime. Understanding the boundary between async Tokio tasks and OS threads is critical.

### Subprocess I/O: use `std::thread::spawn`

Reading from a subprocess's stdout or stderr is blocking I/O. This must happen on an OS thread, not a Tokio task.

```rust
// Correct: OS thread reads from subprocess, sends over async channel
let (tx, rx) = tokio::sync::mpsc::channel::<BuildEvent>(64);

let tx_thread = tx.clone();
std::thread::spawn(move || {
    let reader = BufReader::new(child.stdout.take().unwrap());
    for line in reader.lines().map_while(Result::ok) {
        // blocking_send is safe and correct from a std::thread context
        if tx_thread.blocking_send(BuildEvent::Log { message: line }).is_err() {
            break; // receiver dropped, stop reading
        }
    }
});

// Caller drives the Tokio side
while let Some(event) = rx.recv().await {
    // render, forward, emit...
}
```

`blocking_send` is safe to call from a `std::thread` because it is not running on the Tokio executor — there is no risk of stalling async task scheduling. The panic risk from `blocking_send` exists only inside a `tokio::spawn(async { ... })` future, which is why subprocess readers get their own OS threads.

### Do not read subprocess output on the Tokio executor

The following is incorrect:

```rust
// Wrong: blocks the Tokio executor thread
tokio::spawn(async move {
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    while let Some(line) = lines.next_line().await { ... }
});
```

Use `tokio::process::Command` with async I/O, or use `std::thread::spawn` with blocking reads. Choose based on what the rest of the function's call chain expects.

### Channel capacity

All event channels are created with a bounded capacity of 64. This provides backpressure if a consumer falls behind. Do not use unbounded channels for subprocess output.

---

## Subprocess Invocation

When constructing a `std::process::Command` or `tokio::process::Command`, be defensive about the environment it inherits.

### Merging environment variables

Do not blindly set environment variables that may already exist in the caller's environment. For example, if a build step requires `-Wno-missing-noreturn`, do not do this:

```rust
// Wrong: silently discards any CXXFLAGS the user or parent process set
cmd.env("CXXFLAGS", "-Wno-missing-noreturn");
```

Instead, read the existing value and append:

```rust
// Correct: preserves upstream flags
let existing = std::env::var("CXXFLAGS").unwrap_or_default();
let merged = format!("{existing} -Wno-missing-noreturn").trim().to_owned();
cmd.env("CXXFLAGS", merged);
```

The same principle applies to `CFLAGS`, `LDFLAGS`, `CMAKE_ARGS`, and any other flag-aggregating variables. One `.env()` call per variable.

### An engine's program

llama-server takes options from its environment, so a program out of an engine's folder is run with `gglib_runtime::engine_env::engine_cmd`, never with `cmd` or `async_cmd`. `engine_env_sites_tests.rs` lists every other line that starts a program, with what it starts, and fails on a line that is not listed. It cannot see an engine's path handed to a function that is listed; its head names the functions that would take one. A helper for a system tool takes the tool's name as `&'static str`, so that a path found at run time does not compile.

### Capturing output

Subprocesses that produce output must always be spawned with `Stdio::piped()`. Never use `.status()` or `.output()` on a long-running subprocess that would print to the terminal — those methods either inherit the TTY or block until exit, neither of which is compatible with the streaming event model.

```rust
let mut child = Command::new("cmake")
    .args(&["--build", "."])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()?;
```

---

## Crate Boundaries

CI's `boundaries` job runs `scripts/check_boundaries.sh` on every pull request into `main` and every push to it, and a violation fails the build. The script reads each checked crate's direct dependencies with `cargo tree --depth 1 --all-features --target all`: normal, build and dev dependencies, optional ones, and those declared for any platform. It takes the surface crates from the adapter layer in [`crates/layers.toml`](crates/layers.toml), and checks every other member as a crate that may not depend on one. Of the rules below, only what a bullet says `check_boundaries.sh` rejects or allow-lists is checked, and only on those direct edges, apart from the phone crates' rule, which `scripts/check_phone_closure.sh` checks over the whole dependency closure, and the layer rule, which `scripts/crate_list.py --check` checks; the rest, such as `gglib-db` depending on no other `gglib-*` crate, are not.

**`gglib-core`** — Domain types, port traits, error types and path utilities. May read and write local files and build the process `Command`s other crates spawn (its tokio carries the `fs` and `process` features). Must not depend on a database, HTTP, CLI or UI crate: `check_boundaries.sh` rejects `axum`, `tower`, `tower-http`, `hyper`, `reqwest`, `clap`, `tauri` and `sqlx` there.

**`gglib-db`** — May depend on `gglib-core`, `sqlx` and utility crates, and on no other `gglib-*` crate. `check_boundaries.sh` rejects `axum`, `tower`, `tower-http`, `hyper`, `clap` and `tauri` there.

**`gglib-runtime`**, **`gglib-proxy`**, **`gglib-engine-llama`**, **`gglib-agent`**, **`gglib-download`**, **`gglib-hf`**, **`gglib-mcp`**, **`gglib-gguf`**, **`gglib-broadcast`**, **`gglib-bootstrap`**, **`gglib-build-info`**, **`gglib-integration-tests`**, **`gglib-test-http`**, **`gglib-test-proc`** — the other crates below the surface. Each has a layer in `crates/layers.toml`: `gglib-bootstrap` is in the facade layer with `gglib-app-services`; `gglib-runtime`, `gglib-proxy`, `gglib-engine-llama`, `gglib-download`, `gglib-hf`, `gglib-mcp` and `gglib-gguf` are in the infrastructure layer with `gglib-db`; `gglib-agent` is in the application layer below it; `gglib-broadcast`, `gglib-build-info`, `gglib-test-http` and `gglib-test-proc` are in the utility layer below `gglib-core`; and `gglib-integration-tests` is in the tests layer at the bottom. A crate's normal and build dependencies may name a crate in its own layer or a lower one, never a higher one, and `crate_list.py --check` rejects the rest. Dev-dependencies do not count, which is how `gglib-integration-tests`, at the bottom, reaches every crate. `gglib-broadcast`, `gglib-build-info`, `gglib-test-http` and `gglib-test-proc` depend on no `gglib-*` crate; `check_boundaries.sh` rejects any direct `gglib-*` dependency in `gglib-broadcast`. Must not depend on a surface crate, which `check_boundaries.sh` rejects for every crate outside the adapter layer. It also rejects `axum`, `tower`, `tower-http`, `hyper`, `clap`, `tauri` and `sqlx` in `gglib-runtime`, `gglib-agent`, `gglib-download`, `gglib-hf`, `gglib-mcp` and `gglib-gguf`, `clap`, `tauri`, `sqlx` and `tower-http` in `gglib-broadcast`, `axum`, `tower`, `tower-http`, `hyper`, `reqwest`, `clap`, `tauri` and `sqlx` in `gglib-test-http`, `sysinfo` in `gglib-proxy`, which reads its host's name and free disk only through the `HostFacts` its caller hands it, and `tower`, `tower-http`, `hyper`, `clap`, `tauri`, `sqlx`, `sysinfo`, `gglib-runtime` and `gglib-proxy` in `gglib-engine-llama`, the in-process engine a phone runs in place of llama-server, whose client is `gglib-proxy`; `gglib-proxy`, `gglib-engine-llama` and `gglib-broadcast` depend on `axum`.

**`gglib-app-services`** — The backend bridge: its consumers are `gglib-axum`, `gglib-cli` and `src-tauri`. No surface-specific code. `check_boundaries.sh` rejects `axum`, `tower`, `tower-http`, `hyper`, `clap`, `tauri` and `sqlx` there.

**Surface crates** (`gglib-cli`, `gglib-axum`, `gglib-ffi`, and `src-tauri` as `gglib-app`: the adapter layer in `crates/layers.toml`) — May depend on anything in lower layers. Must not depend on each other, with two documented exceptions, both for hosting the daemon `gglib-axum` builds: `gglib-cli` may depend on it for `gglib daemon run`, and `gglib-app` for the daemon it runs in-process. Splitting that one module into a crate of its own would be more churn than the exceptions are worth. `scripts/check_boundaries.sh` allow-lists exactly these two edges; any other surface-to-surface dependency is a violation, and so is a direct dependency on a surface crate from any crate outside the adapter layer. `check_boundaries.sh` also rejects `axum`, `tower`, `tower-http`, `hyper` and `tauri` in `gglib-cli`, and `clap` and `tauri` in `gglib-axum`.

**`gglib-ffi`** — The Swift-facing surface, built into the dynamic framework an iPhone app embeds, and one of the phone crates below. `check_boundaries.sh` rejects `clap`, `tauri`, `axum`, `tower-http`, `hyper`, `sqlx`, `sysinfo`, `netdev`, `nix`, `iroh`, `modelpipe`, `gglib-runtime` and `gglib-app-services` there: it composes gglib's own crates, and takes no server, database or host probe of its own. The engine it serves is `gglib-proxy` in front of `gglib-engine-llama`. Its only `unsafe` is the `extern "C"` scaffolding `uniffi` expands, which the workspace's `unsafe_code` deny does not report because it comes from another crate's macro; it carries no `allow` for it.

**`src-tauri`** (package `gglib-app`) — The desktop app binary. It depends on one surface, `gglib-axum`, to host the daemon in-process when it cannot launch an external one, and holds its own Tauri event emission in `src/app/events.rs`. It also depends on `gglib-app-services`, `gglib-proxy`, `gglib-core` and `gglib-build-info`. No crate depends on it. `check_boundaries.sh` checks it only as a surface crate: no surface dependency but `gglib-axum`.

**The phone crates** — the crates a phone build compiles, which `PHONE_CRATES` in the `Makefile` lists; nothing else lists them. `make ios-check`, and CI's `ios-check` job, check them for `aarch64-apple-ios`. Their dependency closure for that target, every normal dependency at any depth with each crate's default features, must not reach `sysinfo`, `netdev`, `nix`, `iroh`, `modelpipe`, `gglib-runtime` or `gglib-app-services`: `scripts/check_phone_closure.sh` rejects any of them and prints the path that reaches it, and `make boundaries` runs it. It reads `cargo tree` and builds nothing, so it needs no iOS toolchain. A crate whose closure reaches one of them joins the list once that dependency is behind a port its caller fills.

If your change requires adding a dependency from a lower layer to a higher layer, reconsider the design. The dependency should flow in the opposite direction via the channel/event pattern described above.

---

## Documentation Standards

This codebase has three distinct documentation surfaces. Each has a defined purpose and a defined location. Understanding the split prevents duplication and keeps the right audience reading the right thing.

A fourth surface — [Architecture Decision Records](#architecture-decision-records) — records *why* a decision was made, which none of the three below are for.

### Surface 1: Crate READMEs (badges + an internal structure diagram)

Each crate's `README.md` serves two narrow purposes:

1. **Badges** — metrics surfaced as shields.io endpoint badges (tests, coverage, LOC, complexity) that read from the `badges` branch, in a header block `make readmes` writes (see [Badges Pipeline](#badges-pipeline) below).
2. **An internal structure diagram** — a text diagram of the crate's modules, drawn by hand; `scripts/check_diagram_names.py` checks that every name in it exists in the code. Where the crate sits is the generated graph in [`crates/README.md`](crates/README.md#architecture-overview), which the header block links.

Crate READMEs are **not** the place for API documentation, usage examples, or explanatory prose about how individual types work — that belongs in Rustdoc.

### Surface 2: Module-level documentation (a directory's `README.md`, or a file's `//!`)

Every directory below a crate's `src/`, and below `src-tauri/src/`, has a `README.md` (`check_readmes.sh` checks this). For a directory module that README is its module documentation, pulled into `cargo doc` by an inner attribute on the first line of its `mod.rs`:

```rust
#![doc = include_str!("README.md")]
```

**A directory module is documented by its README alone; a single-file module documents itself with `//!`.** A `mod.rs` that also carries `//!` lines renders them after the README in the generated docs, so what they say belongs in the README's `module-docs` section instead. A single-file module (`foo.rs`) has no README of its own, and its `//!` block is its documentation.

#### README structure

Each submodule README must contain this marker pair (checked by `scripts/check_readmes.sh`):

```markdown
<!-- module-docs:start -->

What the module is responsible for.
What it is **not** responsible for (prevents scope creep).
If part of a streaming pipeline, a table of consumers.

<!-- module-docs:end -->
```

**Example**, abridged from `crates/gglib-runtime/src/llama/download/README.md`:

```markdown
# download

<!-- module-docs:start -->

Pre-built llama.cpp binary download support.

`download_prebuilt_binaries` emits [`LlamaProgressEvent`] on a
`tokio::sync::mpsc::Sender` and is consumed by:

| Consumer | Output                                                        |
|----------|---------------------------------------------------------------|
| CLI      | `indicatif` progress bar                                      |
| Axum     | SSE stream at `POST /api/config/system/engines/llama/install` |

The desktop app reads the Axum stream; it has no consumer of its own.

It is **not** responsible for rendering: no `println!`, no progress bar, no
knowledge of a terminal, an HTTP response or a WebView.

<!-- module-docs:end -->
```

#### Cargo doc link syntax in READMEs

Because the README is included via `include_str!`, it is processed as rustdoc. You can use cargo doc link syntax inside the `module-docs` section:

```markdown
[`DownloadEvent`], [`build_llama_cpp`], [`crate::domain::Model`]
```

These links resolve at `cargo doc` time and show as hyperlinks in the generated docs. They appear as plain text on GitHub — that is acceptable.

#### Adding a new directory module

A new single-file module needs only its `//!` block. A new directory module:

1. Create `README.md` next to `mod.rs` with the structure above.
2. Add `#![doc = include_str!("README.md")]` as the **first line** of `mod.rs`.
3. Fill the `<!-- module-docs:start/end -->` section with a description, ownership boundaries, and any consumer tables.
4. Run `bash scripts/check_readmes.sh --strict` locally — CI enforces this and will fail if the README is missing, incomplete (contains `TODO:`), or if `mod.rs` is missing the `include_str!` attribute.

`./scripts/generate_submodule_readmes.sh --create` writes a stub wherever a README is missing in a directory below a crate's `src/`, below `src-tauri/src/` or below the TypeScript `src/` (except `src/types/generated/`, which is ts-rs output that `check_readmes.sh` also skips); `--dry-run` lists them without writing. A stub has a title and the `module-docs` markers around the `//!` text of the directory's `mod.rs`, or around a `TODO:` line when there is none. In a directory it stubs whose `mod.rs` lacks the `include_str!` line, the script adds the line and puts a `// MIGRATION` comment above any `//!` block: delete that block and the comment yourself. It never touches a README that already exists.

#### Clippy and README content

Because the README is compiled as rustdoc, Clippy's `doc_markdown` lint applies to it. Identifiers that look like Rust code must be wrapped in backticks:

- `HuggingFace` → `` `HuggingFace` ``
- `Q4_0`, `Q8_0` → `` `Q4_0` ``, `` `Q8_0` ``
- `SQLite` → `` `SQLite` ``
- `ReAct` → `` `ReAct` ``

Snake_case module names used as top-level headings must be written in title case (`# Context Pruning`, not `# context_pruning`) to avoid the same lint.

### Surface 3: Item-level Rustdoc (`///`)

All `pub` types, enums, variants, traits, and functions must have a `///` doc comment. One sentence is enough for simple items; use longer descriptions only when the behaviour is non-obvious.

```rust
/// The build completed successfully.
Complete { version: String, acceleration: String },
```

### Comments say what is true now

A comment (`//`, `///` or `//!`) states what the code keeps true now: the invariant first, then, if a reader will need the evidence, one link to it.

- **No history prose.** No "used to", "previously", "was renamed" or "since #N", and no account of how the code got here. That belongs in the commit message and the pull request.
- **Evidence is linked, not kept.** A measurement, a reproduction, a table of runs or a pull request's argument lives in its issue, its pull request, an ADR or an ADR's log. The comment keeps the invariant that evidence supports and one link to it, even when several pull requests contributed.
- **What stays:** the invariant, in the present tense; a link the invariant depends on; the `///` line every `pub` item needs (Surface 3); a safety argument, in full; a compatibility fact about a stored or wire field, with its link; every fenced block in a doc comment; and every intra-doc link definition (`[Foo]: path`) that something still uses.

Guidance, not a rule, and nothing checks it: a doc block on a non-public item is usually under 10 lines. A block that states an invariant or a safety argument is exempt however long it is.

### Doctests run in the `test` job

CI's `test` job runs `cargo test --no-fail-fast`, which runs the doctests along with the unit and integration tests; there is no separate `cargo test --doc` step. In a library crate, an untagged or `rust` code block in a doc comment, or in a README that rustdoc includes, is a doctest, so a dangling import or wrong type in one fails CI. `cargo test --doc` runs them alone; `cargo test --all-targets` does not run them at all, which is why the `test` job never passes it (see [Where the per-crate test numbers come from](#where-the-per-crate-test-numbers-come-from)). When you add a triple-backtick Rust example, make sure it compiles. If an example requires external infrastructure, mark it `no_run`:

````rust
/// ```no_run
/// let events = open_event_stream().await?;
/// # Ok::<(), anyhow::Error>(())
/// ```
````

Private helper functions, unit-test modules (`#[cfg(test)]`), and generated code do not require doc comments.

### Cargo docs deployment

`cargo doc` is deployed to GitHub Pages by the `deploy-docs` job of `.github/workflows/release.yml`, which runs for each release that is not a prerelease. It runs:

```bash
./scripts/doc_workspace.py -- --document-private-items --exclude gglib-app
```

The script runs `cargo doc --workspace --no-deps` with those arguments, then once more per dependency level with that level's doc directories deleted, so each crate is rendered after the crates it links to. A bare `cargo doc` renders a crate as soon as its dependencies' metadata is ready, and rustdoc then leaves a link to another crate's items as a literal path, without a warning, whenever that crate's pages are not on disk yet. A warm `target/doc` hides this; a cold one does not.

The published site redirects to `gglib_core/index.html`, which is the primary API reference. You can preview locally with `make doc` (opens the browser). Do not add a docs deployment step manually — the release workflow handles it.

---

## Architecture Decision Records

`docs/adr/NNNN-kebab-title.md`, numbered sequentially, never renumbered. An ADR's log, when it has one, is `docs/adr/log-NNNN.md`.

An ADR records a decision and the evidence behind it. Rustdoc says what the code does; an ADR says why it is that way and what would have to change for it to be different. The two are complements — a module implementing a decision should link its ADR, and the ADR should name the modules it governs.

### When to write one

- A behaviour is added **because llama.cpp cannot do it, or does it wrong.** Classify it (see [ADR 0001](docs/adr/0001-runtime-capability-tiers.md)) and give it a deletion criterion, or it will be carried forever by default.
- A capability is **deferred to upstream.** ADR 0001's rule is that capability presence is not permission to defer; the measurement that licensed the deferral belongs in an ADR, scoped to the models and build it was taken against.
- A decision was **reached by measurement** and someone will otherwise re-derive it. [ADR 0002](docs/adr/0002-defer-tool-call-constraint-to-llama-cpp.md) exists so nobody re-runs a 60-request sweep to rediscover that upstream already enforces tool schemas.

### Conventions

- **A header block**: `Status`, `Date`, `Depends on`, `Supersedes` and `Superseded by`, and a `Log` line once the ADR has a log.
- **State the scope of the evidence.** "60/60 on one model, one build, one schema" is a finding. "Upstream enforces schemas" is a claim the evidence does not support, and ADR 0002 was overturned by a second model precisely because that distinction was written down.
- **Cite the reproducer.** A measurement that cannot be re-run is an opinion with a table.
- **A kill criterion must name a reading that exists.** Not a counter somebody intends to add, not a number a `debug!` emits into a log nothing collects — a reading a person can actually take, named where it is taken from. A criterion nobody can read is not a criterion; it is a promise that the decision will be revisited, and it will not be. [ADR 0011](docs/adr/0011-stagnation-is-about-prose.md)'s first criterion named `loop_guard_trips` for a question that counter cannot answer, and it took the first live reading, months later, to notice. Where the reading is a survey rather than a tally, name the command that produces it, as [ADR 0009](docs/adr/0009-fit-the-context-to-the-machine.md)'s first criterion names `gglib model explain`.
- **Record zeros with their denominators.** "0 events across 10 requests, 2026-08-28" is a reading; "none" is not, because it cannot distinguish a mechanism that does not fire from one nobody exercised. This matters most for the criteria that are *satisfied* by zeros — "if it stays at zero, delete it" — where the ambiguity is what turns a small sample into a wrong deletion.

### How an accepted ADR changes

An accepted ADR keeps the text it was accepted with. After that its header's `Status`, `Superseded by` and `Log` lines are kept current, and otherwise it changes only by a dated amendment, a retraction's strike, an erratum, or the one move of the readings and bookkeeping already in its body to its log. Everything else goes elsewhere:

- **A change to part of an ADR is a dated amendment, where it changes.** Under the decision, finding or sentence that no longer holds, add a quoted paragraph that begins `**Amended YYYY-MM-DD.**` and says what is true now. The text above it stays. When the amendment reverses a decision, the `Status` line says which: `Accepted; decision 3 superseded (amended 2026-11-13)`.
- **A replacement of the whole decision is a new ADR.** Keep it short, and let its header say what it replaces: `Supersedes: ADR NNNN`. The old ADR's `Status` and `Superseded by` lines then name the new one.
- **Readings and bookkeeping go to the ADR's log**, `docs/adr/log-NNNN.md`: a measurement taken later, a follow-up that landed, a count brought up to date. A log is appended to and never edited, and an entry that cites a line number names the commit it read that line at.
- **A retraction is a log entry plus a one-line strike.** The entry says what was wrong and why. In the ADR the retracted text is struck through, not deleted, and followed by one line that links the entry. ADR 0002 keeps finding 1 beside the finding 4 that overturned it; leaving both is what stops the same reasoning error recurring.
- **An erratum is corrected in place**: a typo, a broken link, a name that was wrong when it was written. A correction that changes what the ADR decided or found is a retraction or a reversal instead.
- **An open arc keeps a log and writes its ADR at close.** While the work a decision belongs to is still moving, its readings and interim decisions go into `log-NNNN.md`, under the number its ADR will take, and the ADR is written from the log when the arc closes.
- **Readings already in an accepted ADR move to its log once.** Readings and bookkeeping still in an accepted ADR's body move to its log verbatim, and each moved block leaves its heading behind as a stub that links the log entry. The same change may rewrite the ADR's `Date` line to list only the changes made in place to its decisions, and the log's preamble to state these rules.

### Handoff briefs

A brief that carries work between sessions is not an ADR and does not need one's ceremony. It is still read as authority by whoever picks the work up, and it is copied forward.

- **Cite a source for every number**: a file path, a PR number, or the command that produced it. A number with no source is a claim wearing a finding's clothes. Because briefs are copied forward, an uncited figure is re-cited by the next brief and arrives three documents later as established fact — the "15 defects" that circulated around ADRs 0009–0011 was 12 verified and 3 deferred, and no document anywhere held either number.
- **Say where a number cannot be re-derived** — a live counter that resets, a one-off session, a reading taken on hardware nobody else has. That is "cite the reproducer" above, applied to a document that is not an ADR: the honest move is to name the gap in the brief, not to leave the figure looking as solid as the ones beside it.

## Badges Pipeline

The test, coverage, LOC and complexity badges in `crates/README.md` and in each crate's own `README.md` are shields.io endpoint badges that read JSON files from the `badges` branch. Nothing on that branch is written by hand.

[`crates/layers.toml`](crates/layers.toml) is the one list of crates. Every workspace member has a row there, and a crate has badges unless its row says `badges = false`, with a `why`. For each crate with badges the branch holds four files:

| File | Counted from | Written after |
|---|---|---|
| `<crate>-tests.json` | The CI run's `rust-test-<crate>.txt` (see below): tests passed over tests run, from every `test result:` line | CI |
| `<crate>-coverage.json` | The Coverage run's `<crate>-lcov.info`. `coverage.yml` measures every crate with badges, less any whose row says `coverage = false` | Coverage |
| `<crate>-loc.json`, `<crate>-complexity.json` | `scc` over the crate's directory, at the commit the run tested | CI |

The branch also holds `version.json`, the workspace version from `Cargo.toml`, written after CI. The root README's stable and release-candidate badges are shields.io release badges, read from the repository's GitHub releases.

`badges.yml` runs `scripts/write_badges.py` after each successful CI or Coverage run of a push to `main`; a red or cancelled run changes nothing. The script deletes every other JSON file on the branch. A badge reads `none` when the run's artifact had no file for its crate, and `pending` until the first run that writes it. The branch's own README lists the files. No README below a crate's top level carries a badge, because the pipeline writes no file for a module.

A crate's README carries its badges, and a line naming its layer that links the workspace diagram, in a block between `<!-- crate-header:start -->` and `<!-- crate-header:end -->`, which `make readmes` writes from `crates/layers.toml`. `make enforce` runs `scripts/crate_list.py --check`, which fails when a member has no row, a crate depends on a layer above its own, a header block is out of date, or a Markdown file links a file on the `badges` branch that the pipeline does not write.

A new crate gets a row in `crates/layers.toml`, then `make readmes`. Its badges read `pending` until the next CI and Coverage runs on `main`.

The README's status card lives on the same branch, as `status-light.svg` and `status-dark.svg`. `status-card.yml` writes them each morning with `scripts/status_card/status_card.py`, which collects the releases, llama.cpp's pin and the merged pull requests through `gh` and draws both files from that. `write_badges.py` deletes only JSON files, so neither pipeline removes the other's. A pull request that changes the script runs its self-test, which compares the light card drawn from a fixture with a golden copy; the script's header says how to refresh that copy after a deliberate change to the drawing.

### Where the per-crate test numbers come from

`scripts/split_test_output.py` cuts one `rust-test-<crate>.txt` per crate out of the single workspace `cargo test` run, by the package each test binary belongs to. Two consequences worth knowing:

* **The `test` job keeps no crate list.** Every package with test targets gets a file.
* **Do not add `--all-targets` to the test run.** It would silently drop the doctests, which that run is the only thing executing. `split_test_output.py` fails a green run that produced no `Doc-tests` sections, so the mistake is caught rather than absorbed.

---

## Development Workflow

### Prerequisites

- Rust 1.97.1 (managed via `rust-toolchain.toml` — `rustup` will install it automatically)
- Node.js 20.19+, 22.12+ or 24+ (see below)
- Platform system libraries (`gglib config check-deps` is the live dependency check; `make check-deps` runs it once gglib is built, after checking the toolchains itself)

Run `make setup` for a one-command first-time setup on macOS. On Linux, run `cargo run -p gglib-cli -- config check-deps` first: it lists the system packages to install.

### Node Version Management

The repo pins Node 24 via `.nvmrc` — the single source, and what CI reads. Any of the following version managers will auto-activate the right version when you `cd` into the repo:

**Recommended — [mise](https://mise.jdx.dev)** (polyglot: manages Node, Ruby, Python, and more in one tool; works on Linux and macOS)
```sh
# Install mise (once per machine)
curl https://mise.run | sh
# Add to your shell — e.g. for fish:
echo 'mise activate fish | source' >> ~/.config/fish/config.fish

# In the repo — install the pinned Node version
mise install
```

**Alternative — nvm or fnm** (Node-only managers; both read `.nvmrc` automatically)
```sh
# nvm
nvm install   # reads .nvmrc
nvm use

# fnm
fnm install   # reads .nvmrc
fnm use
```

**Manual fallback** — install Node 20.19+, 22.12+ or 24+ directly from [nodejs.org](https://nodejs.org) and verify with `node --version`.

> **Note:** if you ever see `EACCES: permission denied` on `npm install -g`, that means the active Node is a system-owned binary. The fix is always to switch to a version-manager-managed Node — never `sudo npm install -g`.

### Common commands

```bash
# Compile-check without producing artefacts (fastest feedback loop)
make check

# Run all tests
make test

# Format code (must be clean before commit)
make fmt

# Run Clippy — treat all warnings as errors
make lint

# Build and open Rustdoc locally
make doc

# Run all pre-commit checks in sequence: fmt, lint, test, lint-web,
# typecheck-web, deadcode-web, test-web, boundaries, unused-deps, enforce,
# adr-readings, bindings-check, doc-check
make pre-commit
```

### Your data while developing

A build from this checkout uses the same data folder as an installed gglib:
your real library, settings and llama.cpp install (`gglib config paths` shows
the folder and which binary is running). `make install` warns when another
`gglib` on `PATH` is shadowed. An installed copy that is too old for the
library hands its command to a copy on `PATH` that opens it; a build run
from `target/` is refused and names that copy. `make uninstall` asks three things before it
deletes anything, each with No as the default: whether to remove the build,
whether to delete that folder and the desktop app, and whether to delete your
downloaded models.

To work against a library of your own, for example while changing the
database schema, give the build its own folder, its own daemon port and its
own endpoint port. The installed gglib's endpoint usually holds 8080, the
port a new folder starts with, and `up` then says the port is in use:

```bash
export GGLIB_DATA_DIR="$PWD/.dev" GGLIB_DAEMON_PORT=9888
cargo run -p gglib-cli -- config set proxy-port 8081
cargo run -p gglib-cli -- up
```

The whole schema is `crates/gglib-db/src/schema.sql`, and a new library is
made from it. A change to it, or to the form of what a row stores, raises
`SCHEMA_GENERATION` in `crates/gglib-db/src/setup_generation.rs` and
rewrites the snapshot with
`GGLIB_UPDATE_SCHEMA_SNAPSHOT=1 cargo test -p gglib-db schema_snapshot`; the
`schema_snapshot` test fails until both are done. Nothing converts a library
from one generation to the next: until 1.0.0 a schema change makes a new
library. A build refuses a library of any other generation and leaves it as
it was, so a build of your change refuses the library your installed gglib
uses; give it a folder of its own, as above.

### Working on the frontend

```bash
npm ci               # Install what package-lock.json says, without rewriting it
npm run dev          # Start Vite dev server
npm run test:run     # Run Vitest suite
npm run build        # Production build (required before integration tests)
```

`npm run test:run` is the jsdom suite. `tests/ts/browser/` runs in real engines instead, Chromium and WebKit through Playwright; its README says why:

```bash
npx playwright install chromium webkit   # Once, and again when package-lock.json moves Playwright
npm run test:browser                     # Run tests/ts/browser/ in both
```

### Testing with feature flags

Some crates have conditional compilation gated on feature flags. A plain `cargo test` will use default features. To test a specific feature combination:

```bash
cargo test -p gglib-db --features test-utils
cargo doc  -p gglib-db --features test-utils
```

### Known failures on macOS and Windows

Linux's `test` job passes every test. On macOS and Windows some tests do not pass yet, and `test-cross-os` holds each run to a list of them: `scripts/known-failures/macos.txt` and `windows.txt`, one sorted row per test, `<package> <target> <test>`. The lists only shrink ([ADR 0029](docs/adr/0029-ci-runs-the-rust-tests-on-linux-macos-and-windows.md)).

- **A change that makes a listed test pass deletes its row in the same pull request.** The job fails until it does, and names the row.
- **A row is never added for a test that passed.** A failure that is not listed is a regression on that OS: fix it, or gate the test to the platforms its code runs on, with the reason.
- **A test binary that crashes or hangs on one OS has no row form.** The job fails for that binary as a whole and names the tests still running.
- **To read a run by hand,** download its `test-run-<target>` artifact and run `scripts/known_failures.py check --list scripts/known-failures/<os>.txt cargo-test-artifacts.json rust-test-output.txt`. With `--update` it rewrites the list as that run's failures.

### A fake HTTP server in a test

A hand-written stand-in server in a test (one that is not `axum::serve`) takes each connection from `gglib_test_http` (`accept`, or `incoming` and then `Incoming::request`; `blocking::` for `std::net`), never from `TcpListener::accept` or `incoming` directly; `clippy.toml` refuses those, and axum's `Listener::accept`, everywhere else. The helper hands a stream over only once the request has been read whole, because an answer written first can reach hyper before hyper has sent its request, and hyper cancels it (#1553). A test about the connection itself (was it dialled, is it held open unanswered) takes an `Incoming` and holds or drops it without reading it.

### A test gated to Unix

A test gated to Unix (`#[cfg(unix)]`, `not(windows)`, a Unix `target_os`, a `cfg_attr(windows, ignore)`, or a module or file gated that way) needs a twin that runs on Windows, unless the code it tests is itself Unix-only: permission bits, signals, symlinks. Then its gate says so in a line. A test that needs a child process does not write a `#!/bin/sh` script or start `sh` or `sleep`: `gglib_test_proc::install(dir, "llama-server", "argv <path>\nsleep 60")` puts a program that follows those instructions at `dir/llama-server` (`.exe` on Windows), and the crate's README lists the instructions. A test that needs a folder reached under a second name does not call `std::os::unix::fs::symlink`: `gglib_core::paths::link_folder(target, link)` makes a symbolic link on macOS and Linux and a junction on Windows, and its doc says what a test can rely on. A link to a file stays Unix-only, since Windows lets an ordinary account make one only in Developer Mode. A test that needs a folder no file can be made in does not take the write bits off its mode: `gglib_core::paths::unwritable_folder(folder)` does that on macOS and Linux and adds a deny entry on Windows, until its answer is dropped. Windows still lets a folder be made in it, so a test that needs that refused stays Unix-only. `make enforce` runs `scripts/check_unix_only_tests.py`, which counts each crate's Unix-only tests against `scripts/unix-only-tests-baseline.txt` and fails a crate whose count rose; the script's header says what it counts. When a count falls, or rises with a test of Unix-only code, write the new count in the same change:

```bash
./scripts/check_unix_only_tests.py --list     # each file's count
./scripts/check_unix_only_tests.py --update   # rewrite the baseline
```

### A test names its data root

A build made for tests never answers a test with your real gglib data folder. There, `gglib_core::paths::data_root()` and everything built on it (the database, the pidfile directory, the llama.cpp and image-engine installs, the logs) panic in a test that has named no root, and the message names the fix. It is a panic and not an error because the code under test can take an error for "nothing is installed", and the test then passes on the wrong grounds:

- **A test that reaches any of them starts with `gglib_core::paths::isolate_data_root()`.** It gives the test binary a temporary root for the life of its process. gglib-core's own unit tests set `GGLIB_DATA_DIR` with `EnvVarGuard` under `ENV_LOCK` instead, because a root for the whole process would override theirs. A test that starts `gglib` as a child sets `GGLIB_DATA_DIR` on the command: the child is a program, and a program is not refused.
- **The refusal is certain for a test run alone, and depends on order in a full run.** The root is set once for a process, so a test that names none is refused when it runs before the first test in its binary that names one, and passes after it, on that test's root. It reaches your folder in neither case. When CI fails with "A test asked for the user's own gglib data folder" in a test your change did not add, the test was always missing the line and this run put it first: add `isolate_data_root()` at its top in the same pull request.
- **Where it is compiled.** In gglib-core's unit tests, and in any build with gglib-core's `test-utils` feature. Every crate that depends on gglib-core turns the feature on in its `[dev-dependencies]`, so `cargo test -p <crate>` is held as the workspace run is; a new crate does the same. An ordinary build has none of it.
- **Only a program's `main` calls `gglib_core::paths::this_is_a_gglib_program()`.** It is how a `gglib` that a test run built still serves your folder, and `clippy.toml` refuses the call anywhere else.

### Lockfile discipline

`Cargo.lock` is committed and must stay consistent. Before anything builds, the `test` job runs `cargo metadata --locked` for the workspace and for `src-tauri`, which fails when the lock does not already satisfy every manifest. After editing a `Cargo.toml`, run `make check`, which records the change in the lock, and commit the result. To move one third-party crate, run `cargo update -p <crate> --precise <version>`, and name in the PR every version the lock diff moves. Never run `cargo generate-lockfile`: it re-resolves every dependency against whatever the registry holds that minute, so its diff carries third-party upgrades nobody reviewed.

### Unused dependencies

CI's `boundaries` job runs `make unused-deps`, which is `cargo shear --deny-warnings`. It fails on:

- a dependency a crate declares and none of its targets names;
- a dependency under `[dependencies]` that only the crate's `tests/` name, which belongs under `[dev-dependencies]`;
- an entry in `[workspace.dependencies]` that no member takes;
- an optional dependency nothing names;
- an `ignored` entry that is not needed.

[cargo-shear](https://github.com/Boshen/cargo-shear) reads the source as text and compiles nothing. Code for another platform or behind a feature therefore counts as a use, and so does a `#[cfg(test)]` module under `src/`: a dependency that only unit tests name passes under `[dependencies]`, so put it under `[dev-dependencies]` yourself.

A dependency that no code names but the build needs goes in that crate's `ignored` list, with the reason on the line above it:

```toml
[package.metadata.cargo-shear]
# Named nowhere in code: it sets the features of the SQLite that sqlx links.
ignored = ["libsqlite3-sys"]
```

Install the tool with `cargo binstall cargo-shear` or `brew install cargo-shear`. `cargo install cargo-shear`, run from this checkout, builds it with the toolchain `rust-toolchain.toml` pins, which can be older than the tool needs.

### Dependency updates

Dependabot (`.github/dependabot.yml`) checks once a week at 06:00 (Australia/Brisbane), cargo on Monday, npm on Wednesday, GitHub Actions and the status card's Python requirements file on Friday, and opens grouped PRs: cargo and npm with minor and patch updates only, and GitHub Actions with majors included, except for the actions only a release runs. The release-please CLI that `release-please.yml` runs is pinned in `scripts/release-please` and has an entry of its own on Friday, minors and patches only. A new version is proposed once it is three days old. When the set of updates a group would carry changes, Dependabot opens a new PR for the group and closes the old one as superseded, so the open one is always the one to merge. Once security updates are switched on in the repository's settings, they arrive whenever an advisory does, grouped per ecosystem, labelled `security`, with `[security]` after the commit prefix in the title. A Dependabot PR is squash-merged as Dependabot wrote it: its author, subject and trailers stay as they are, and its branch is named `dependabot/…`.

- **Merge one as it is once its checks pass.** `main` merges a PR that is behind it, so a Dependabot PR is not brought up to date first; `@dependabot rebase` is for one that conflicts with `main`. Between its weekly runs Dependabot does not rebase a PR that is merely behind `main`, nor any PR once it has gone 30 days unmerged. Never press **Update branch**: it pushes a merge commit onto Dependabot's branch, and Dependabot stops rebasing a PR once anyone else has pushed to it.
- **Merge nothing while a branch's version is untagged.** CI's `release` job tags a version that has no `v<version>` tag the next time CI passes on `main` or on a maintenance line, on the commit that set that version, so a later merge cannot ship it from its own tree. If a release failed before its tag, re-run CI's `release` job first. The release PR follows the same rule: `release-please.yml` runs after a green CI run on the branch and fails at once if that version is not tagged.
- **A red PR is fixed in a PR of your own.** Open one that makes the same bump and the code fix together, titled for what the change does, and never push onto Dependabot's branch. For the `ts-rs` group the fix is usually `make bindings`. Once yours merges, comment `@dependabot recreate` on the group PR, which closes it, and opens a new one from `main` if the group still has updates to carry.
- **Majors and Tauri minors are bumped by hand, with their partners.** For a `0.y` crate a new `y` counts as a major. The npm `0.x` packages (`@assistant-ui/react`, `lucide-react`) get patches only, in `npm-zero-major`, because npm counts 0.11 → 0.15 as a minor. `tauri build` refuses to run when the `tauri` crate and `@tauri-apps/api`, or `tauri-plugin-dialog` and `@tauri-apps/plugin-dialog`, differ in major or minor, and no PR job runs it, so each pair moves together in one PR. The manifests hold each pair to its minor (`~2.12` and `~2.8` in `Cargo.toml`, `~2.12.0` and `~2.8.0` in `package.json`, with `@tauri-apps/cli` on `tauri`'s), so a Tauri minor is a change to those ranges on both sides, re-locked, and neither `cargo update` nor `npm update` moves one half alone. `scripts/check_tauri_pairs.py`, one of `make enforce`'s checks, reads both lockfiles and fails a PR that leaves a pair on two minors, whatever moved it. A security update ignores these rules, and a patch elsewhere can drag a Tauri minor in through `Cargo.lock`: close such a PR and make the bump in your own, with its npm twin. `gtk` and `libloading` stay on the versions Tauri resolves, and `sqlx` moves with `libsqlite3-sys`, because the build can hold only one `libsqlite3-sys`.
- **Test-run what only a release exercises.** PR CI never runs `release.yml`. Before merging a `tauri-crates` or `tauri-npm` PR, or an Actions PR that changes `release.yml`, run `gh workflow run release.yml --ref <its branch> -f test_run=true` and wait for it to pass. A test run builds every asset, smokes each OS's as a release does, and keeps them as `dryrun-*` artifacts, and skips the steps that attest, publish and deploy; it never reaches `release-tag.yml`, which tags. So a major of an action used only in those steps, or of `actions/github-script`, is bumped by hand.
- **`brace-expansion` is held by `overrides` in `package.json`**, not by a range Dependabot edits. A fix that needs a version outside `^5.0.8`, or outside `^1.1.17` under `minimatch@3`, is made there by hand; `//overrides` says why the carve-out stays.
- **To update without waiting for Dependabot, run Update dependencies.** Actions → Update dependencies → Run workflow, or `gh workflow run update-deps.yml -R mmogr/gglib [-f ecosystem=npm|both] [-f package=<name>]`, opens one PR with the newest versions the ranges allow, even ones under three days old, listing every package that moved, or opens nothing when nothing is newer. It takes Tauri patches, never a Tauri minor, which the ranges hold, and its PR says when Tauri moved.

### The engine pins

gglib installs one release of each engine: llama.cpp's `PINNED_LLAMA_RELEASE` (`crates/gglib-core/src/domain/engine_pins.rs`, which `scripts/llama_pin.sh` prints) and stable-diffusion.cpp's `PINNED_SD_RELEASE` (`crates/gglib-runtime/src/sd/install/release.rs`). Every install takes the pin, whether it is a download or a source build, which clones the pinned tag; an update is an install of the pin over an older one. [ADR 0001](docs/adr/0001-runtime-capability-tiers.md) makes moving a pin a deliberate event: bump the constant, record `contracts/upstream/` again, run the suite, and ship the bump in a PR of its own.

- llama.cpp tags a `b<n>` release on nearly every merge. Since about `b10566` (2026-08-21) they are marked prereleases. The `v*` releases (`releases/latest`) carry no binaries, only a `nightly-tag.txt` naming the `b<n>` they point at. Take that `b<n>` when moving the pin.
- stable-diffusion.cpp tags `master-<n>-<commit>`. Take the newest by `n`, never `releases/latest`, which can lag.
- `engine-pins.yml` proposes each bump. Every Monday, or when run by hand, it reads each engine's releases that are three days old and not prereleases, takes the candidate by the two rules above, edits the pin's one line, records the candidate into `contracts/upstream/` as CI does, and opens a `chore(deps):` pull request from `chore(deps)/<engine>-<tag>` with the pin and the recordings in one commit. Its body leads with the ADR readings that moved. It proposes a candidate once, and nothing newer for an engine while one of its pin pull requests is open, so a closed candidate is not proposed again. A run by hand can name the engine and a release of it (Actions → Engine pins → Run workflow, or `gh workflow run engine-pins.yml -f engine=llama.cpp -f version=b13642`), for a model the usual candidate is too old for: that release is proposed once it has been out for an hour, and its body says so; one that cannot be proposed fails the run with the reason. Push fixes and new recordings onto its branch (Update branch is fine too: the workflow never rebases it). CI checks that pull request.

- **Try a release before the constant moves.** `GGLIB_LLAMA_RELEASE=<tag> gglib config llama install --force` (or `GGLIB_SD_RELEASE` and `config sd`), then `status`; `--force` installs the tag whatever is there. Without the variable, a later release reads as newer than the pin and is kept; an earlier one reads as older, and `gglib serve`, `gglib up` and the app offer the pin in its place.
- **Check what the bump meets.** CI checks it on a pull request into `main` or in a joined stack. The `CLI Check` legs on Linux, macOS and Windows install both pinned engines and run `gglib-runtime`'s ignored tests, which hold every launch flag and fixed value gglib passes to llama-server, llama-bench and sd-server to that binary's own `--help` (CI runs their `--version` directly), and every platform row of both download tables to the pinned release's assets. A failure there names the flag, the value or the row. The Linux leg also reads the newest glibc the installed stable-diffusion.cpp build asks for and holds `PINNED_SD_LINUX_GLIBC` (beside `PINNED_SD_RELEASE`) to it: gglib refuses that download on a system with an older glibc and builds from source there. A bump whose Linux builds ask for another glibc fails until the constant moves with the pin, and the README's line on which Linux the image download needs moves with it. That leg and `engine-pins.yml`'s recorder run on `ubuntu-26.04` for those builds; everything gglib ships is built on `ubuntu-24.04`. A launch proves the flags parse, not what a real model does.
- **Read the recordings' diff.** The same legs start the pinned llama-server on two tiny models and record what it answers into `contracts/upstream/`, report-only for now: a difference shows in the step summary of `Compare with contracts/upstream`. On a bump the workflow commits the new recordings beside the pin; when its body says the recorder did not run, or you move a pin by hand, commit them from `make record-upstream` or from the Linux leg's `upstream-recordings` artifact unpacked into `contracts/upstream/`. A pin moved without them fails `Test (Rust)`, which holds each engine's `version.txt` to its pin. `<engine>/routes.txt`, the routes each server's Linux build holds as text, is compared in a step of its own on the Linux leg, and that one blocks: a list that is missing or differs from the pinned Linux build fails the leg until `llama/routes.txt` and `sd/routes.txt` from its artifact are committed. `make enforce` holds the routes gglib asks sd-server to `sd/routes.txt` (`scripts/check_sd_routes.py`), so a bump whose server dropped one is red there. Their diff is the reading: new `--help` flags (ADR 0012's survey), new routes, new keys in `shape.txt`, and new values in `observed.json`. A `<tool_choice>_grammar.<template>.status` that is not 200 is a tool question the engine refused: its grammar readings are not in the recording, and `ADR criterion moved` fails until what the recorder sends is put right and recorded again. The approvals of those readings stay.
- **Read what upstream did near gglib's own features.** `contracts/upstream/overlaps.json` names each gglib feature an engine could come to do itself (residency, the slot cache, context fitting, the tunnel, template caps, reasoning, tool calls, MCP, downloads, sd's recipes), with its ADR, the gglib paths that hold it, and what of upstream to watch: files, README headings, the identifiers behind its flags and routes, its words, the recorder's readings. The body's "Upstream work near gglib's own features" section (`scripts/engine_pin_overlaps.sh`) lists, per row, what moved near it in the range: a new or changed flag by its identifiers, a source file added under the server folder, a README section that grew, a route that came or went under the row's route prefix, a commit touching the row's files whose subject uses its words, a reading that changed. Whatever matched no row is folded at the end; a path or heading a row names that upstream no longer has is said, and so, above the rows, is a route gglib asks that went. It is a reading, not a check: the question for each line is whether gglib's version can now go, and the answer is an issue or a note in the approval. The body's "Recorded on" line names every flag, and every route the Linux build holds as text, that came or went, whether or not a row holds it. New code that rewrites a request for an engine, or a reply from one, gets a row: `make enforce` runs `scripts/check_overlaps.sh`, which holds the rows to the tree, and every file in the folders `contracts/upstream/rewriting.json` names to a row or to a sentence in that file saying why no engine could come to do it.
- **The in-process engine is recorded beside llama-server.** A phone runs llama.cpp in-process (`gglib-engine-llama`) where a desktop starts llama-server, and `contracts/upstream/llama-inproc/` is what that engine answered the recorder's questions with, on the same models, at the pin: `make record-upstream-inproc` on a Mac, after `make phone-llama` and with `GGLIB_ENGINE_MODELS_DIR` set. `Test (Rust)` holds it to `llama/` on every OS from the committed files: each `shape.txt` line one llama-server answered, the lines gglib reads present, its `version.txt` at the pin, each dateless template's render byte for byte, and tinygemma3's greedy reply the same: its visible pieces, its token count and its `finish_reason`. On a llama.cpp bump the workflow's macOS job takes the Linux job's recordings, builds `llama.xcframework` at the candidate, records the in-process engine beside them and hands both over, so the pull request carries both; when its body says the in-process engine was not recorded, record it with `make record-upstream-inproc`, or from the macOS leg's `upstream-recordings-aarch64-apple-darwin` artifact. A function the candidate renames or retypes fails `phone-llama`; a render or a reply the engine no longer gives alike fails `Test (Rust)`, which names the template or the reading.
- **Approve each ADR reading that moved, from the pull request.** Every reading in `observed.json` that an ADR's criterion names carries the quote, and the `ADR criterion moved` check fails until `contracts/upstream/llama/approvals.json` agrees with it. When it fails on a pull request from this repository, the job posts one comment with each moved reading, its ADR's criterion and the `/approve` lines to choose from, brackets to fill, and removes the comment once the check passes. Comment on the pull request, one line per reading and the comment starting with the first: `/approve <reading> <note>`. The note says what was decided: `deleting <stage> (#<issue>)`, `keeping, because <reason>`, `probe changed in this PR` when a gglib change moved it, or `first reading, <tag>` for a reading that is new; `/approve <reading> remove` drops an approval whose reading the recording no longer names for an ADR. `approve-reading.yml` hears the owner's comment, writes the file with `scripts/approve_reading.sh`, commits it on the branch and pushes with the App's token, so CI runs again; the comment gets 👀 then 🚀, or one reply naming the bad line. `make adr-readings` runs the check and lists the readings no recording takes.
- **Try the engine before merging a bump.** CI proves a candidate starts and takes gglib's flags; it cannot use it. On your own machine, `make engine-trial PR=<number>` does (`scripts/engine_trial.py`, whose header lists every step and check). It copies the engine the `gglib` on your PATH uses, checks it, installs the pull request's release over it with the override above, makes the same checks, and writes a report in `engine-trial/<number>/` in gglib's data folder. For llama.cpp it asks your default chat model, or one that is loaded or the smallest when there is no default (`MODELS="4 5"` names others): a plain question, a question whose answer a tool must read from a file, a streamed tool call through the endpoint, which must be on, and one turn of a chat; the report has the load time and the tokens a second, old against new. For stable-diffusion.cpp it draws with one image model of each family that has its files, the loaded one or else the smallest, and asks which before it starts where a family has more than one (`MODELS` names them outright), stops a draw part-way, draws in a chat and looks for folders left behind; the report has the old and new pictures side by side. Models loaded on the engine are unloaded first, and stay so. A run that fails or is interrupted, and one whose candidate fails a check, puts your old engine back; a candidate that passes stays installed, and `make engine-trial-revert PR=<number>` puts back what you had. Nothing is built, and the database and models are your own. `make engine-trial-rehearse ENGINE=llama`, or `ENGINE=sd`, makes every check with the engine you have on both sides, and installs and posts nothing.
- **Decide what to do about each thing the candidate added.** The run lists every flag and route the candidate has and the old engine has not, from `--help`, from the paths inside the two servers and from the pull request's recordings, asks each new route one GET under gglib's own flags, and matches each against `contracts/upstream/overlaps.json`. `make engine-trial-approve PR=<number>` shows the recommendation, and for stable-diffusion.cpp the pairs, takes the additions that are off (a flag gglib does not pass, a route that refused its GET with 401 or 403) and match nothing gglib does with one Enter, and asks about each other one: nothing to do, gglib should use it, or it replaces gglib's code. It refuses a candidate that failed a check; if a check is wrong, fix the check. It asks for the release to be typed on a terminal, then posts a `/tried` comment. When llama.cpp gained flags it also prints an `/approve help_diff.options` line made of your decisions, for you to comment if `ADR criterion moved` is red on that reading.
- **An approval is of one commit.** The Engine trial workflow hears only the owner's comment, refuses one that names another commit than the pull request's head or leaves a new flag or route of the recordings undecided, and records the rest as `contracts/upstream/<engine>/trial.json` on the branch (`scripts/record_trial.sh`). `Test (Rust)` holds each pin to that record, so until then a bump is red there, and on the macOS and Windows test legs, by design. A later commit that changes anything but the records fails `Scope` (`scripts/check_trial_head.py`); main can be merged in. Approve again to cover it: that needs no new run. A pull request from another repository may not change a record, and the box in the body is ticked for the reader: nothing reads it. Neither the squash message nor the ADR logs carry readings: the recordings are the record. On a llama.cpp bump the workflow also puts Qwen3.5-0.8B through three probes (a tool call, split reasoning, an image in a tool message) into `contracts/upstream/llama/tier3/`, which no check reads.
- **llama.cpp for the phone is built at the pin.** Upstream's released `llama-<tag>-xcframework.zip` has no iOS simulator slice, so `make phone-llama` builds llama.cpp's own `llama.xcframework` instead: `scripts/apple/build-llama-xcframework.sh` runs upstream's `build-xcframework.sh`, unchanged, for `ios-device`, `ios-sim` and `macos` in a shallow clone of the pinned tag, into `target/apple/llama-<pin>/` with a zip and `pin.txt`, and `scripts/apple/check-llama-xcframework.sh` holds each slice to the `llama.h` functions the phone engine calls. A function a bump renames or drops fails that check, in CI's `phone-llama` job, whose cache is keyed by the pin, the runner's Xcode and the build script, so a bump builds the framework again. The same job then compiles the phone engine's C shim (`crates/gglib-engine-llama/csrc/`) against the pin's `llama.h`, where a function a bump retypes or deprecates is a compile error, runs the decoder's tests on the Mac's slice with the recorder's tiny models, and lints it for the Mac, the iPhone and its simulator; `make engine-llama-test engine-llama-clippy` does the same locally, after `make phone-llama` and with `GGLIB_ENGINE_MODELS_DIR` set. A call the shim gains goes into the check's list in the same change, which the check holds it to.

### The Swift framework

`gglib-ffi` is the crate an app links, as `GglibFFI.xcframework`: a dynamic framework for iOS, the iOS simulator and macOS (`aarch64` only), with the Swift `uniffi` generates for it committed in `crates/gglib-ffi/swift/`. Each slice links llama.cpp's own `llama.framework` at the pin (the crate's `llama` feature), which an app embeds beside it. The crate builds and tests as plain Rust on every OS, with a scripted decoder behind its served engine, so `make pre-commit` covers it on Linux. Its README has the layout; the scripts in `scripts/apple/` each say what they do.

- **A change to its exported surface regenerates the binding.** Run `make ffi-binding` and commit `crates/gglib-ffi/swift/` with the Rust. The generated Swift carries `uniffi`'s API checksums and stops with a fatal error at its first call when they disagree with the framework's, so `ffi-apple`'s `make ffi-binding-check` fails a pull request whose committed copy is stale.
- **On a Mac with Xcode, `make phone-llama ffi-xcframework-fast ffi-smoke`** builds llama.cpp's framework at the pin and this one against it into `target/apple/`, checks each slice, and calls it from a scratch Swift package, which serves tinygemma3 from `GGLIB_ENGINE_MODELS_DIR` and streams one reply from it. `make ffi-xcframework` is the optimised build a release ships. Neither boots a simulator.
- **A local Xcode is not CI's.** `ffi-apple` builds with the runner's default Xcode, which is what ggchat's CI builds the app with. A local build with another Xcode proves the scripts; CI proves the framework.
- **A release attaches the frameworks and the Swift.** `release.yml`'s `build-phone` job restores or builds `llama.xcframework` with the `llama-xcframework` action, runs `make ffi-xcframework` and `make ffi-smoke` with the runner's default Xcode, then `scripts/apple/package-release.sh`, which writes `GglibFFI-<version>.xcframework.zip` (the XCFramework at the archive's root, where SwiftPM looks for a binary target's framework), `GglibFFI-swift-<version>.zip` (the generated Swift, header and modulemap, and a `binding.json` naming the gglib version, `uniffi` version and llama.cpp pin) and `llama-<version>.xcframework.zip` (the zip `build-llama-xcframework.sh` made of llama.cpp's framework at the pin), and checks all three as an app meets them. They go into `SHA256SUMS` and carry provenance like every other asset; each framework archive's line there is what `swift package compute-checksum` reports, so it is the checksum an app pins. `publish` waits for this job as for the others, so a failed framework build publishes nothing. Locally, `make phone-llama ffi-xcframework ffi-smoke` and then `scripts/apple/package-release.sh <version> <dir>` run the same steps.
- **`uniffi` stays on the minor modelpipe-ffi uses.** Both bindings sit in one app and their headers share the definitions behind `UNIFFI_SHARED_H`, so a move to another minor is made in both repositories together; `build_info`'s test fails on any other.

### Stacked pull requests

A change that splits into several concerns goes up as a stack: one PR per concern, one commit per PR, each PR based on the branch of the PR below it, and the bottom one on `main`. The chain is joined into a GitHub stack ([stacked pull requests](https://docs.github.com/en/pull-requests/reference/stacked-pull-requests), a public preview). In a stack, CI runs on every PR and not only on the one into `main`, a merge lands a PR together with every PR below it, and GitHub rebases the PRs that are left.

- **Join the chain into a stack when its PRs are opened.** `gh stack submit` opens the PRs and the stack together. `gh stack link <bottom> … <top>` joins PRs that already exist, by number or by branch. On the website, a new PR whose base is another PR's branch offers **Create stack**. A chain that is not joined gets none of the above: its upper PRs get no CI run, because `ci.yml` runs only for a PR into `main`, and nothing rebases them after a merge.
- **Keep the stack one line.** A stack is a single chain, so a PR has at most one PR on top of it. Two changes that build on the same PR go one after the other.
- **Fix a PR in the middle by amending its commit, then rebase the PRs above it.** From that branch, run `gh stack rebase --upstack` and then `gh stack push`. Without `gh stack`'s local tracking, rebase each branch above with `git rebase --onto <new head below> <old head below> '<branch>'`, and push them together with `git push --force-with-lease --atomic origin '<branch>' …`.
- **Merge once every PR to land is green, with squash, from the highest of them.** The merge box of a stacked PR shows the whole stack. Merging a PR lands it and every unmerged PR below it in one step, as one squash commit per PR, and the next PR up becomes the bottom. From a terminal it is `gh stack merge <PR number> --squash`. If GitHub will not merge the group, merge the bottom PR alone and wait for the next one's CI.
- **Never merge a stacked PR with the bypass.** After a merge that bypasses `main`'s ruleset, GitHub retargets the next PR and leaves it un-rebased. It did so after 21 of the 22 bypass merges counted in this account's stacks, and after 1 of the 12 merges made without the bypass.
- **Never pass `--delete-branch` to `gh pr merge` when another PR is based on that branch.** It deletes the branch itself, and GitHub then closes the PRs based on it instead of retargeting them ([cli/cli#1168](https://github.com/cli/cli/issues/1168)). The repository deletes a merged branch on its own.
- **Do not change a stacked PR's base, and do not set it to auto-merge.** GitHub refuses a base change on a PR that is in a stack, and moves the base itself when the PR below merges. Auto-merge is not supported for stacked PRs.
- **A PR that GitHub left un-rebased is rebased onto `main` past its parent's old head.** That is the state after a bypass merge, for a PR outside the stack, and when GitHub's rebase conflicts. Branch names hold parentheses, so quote them.

  ```bash
  git fetch origin
  git rebase --onto origin/main <parent's old head> '<branch>'
  git range-diff <parent's old head>..'origin/<branch>' origin/main..HEAD
  git push --force-with-lease origin '<branch>'
  ```

  `gh pr view <parent> --json headRefOid` gives the parent's old head, which GitHub keeps after the branch is gone. `range-diff` must mark every commit `=`: any other mark means the rebase changed a patch.
- **A stacked PR that gets no CI run after a push is opened again as a new PR from the same branch.** Its merge ref is gone ([github/gh-stack#319](https://github.com/github/gh-stack/issues/319)), and closing and reopening the PR does not bring it back.

### Releases

A release candidate is cut by merging a pull request. CI's `release` job (`release-tag.yml`) tags it: when CI passes on a push to `main` whose version has no `v<version>` tag, it tags the commit that set that version, makes the GitHub prerelease with generated notes, and dispatches `release.yml` with the tag. A stable version is tagged by Promote, from the candidate's tag, and never passes through `main`; `release-tag.yml` would also tag one set on `main` by hand, after the same checks, that it is its last candidate with only the version changed and that it is not below the newest stable; it then makes the release the latest, with notes since the stable version before it, and moves `stable` to it. `release.yml` builds every asset from the tag in a run of its own, which cancelling CI does not touch, and attaches them all at once, `SHA256SUMS` last, only when every build has passed. Every stable version has first been out as a release candidate, `X.Y.Z-rc.N`, and ships exactly that candidate's code.

- **To tag without waiting for CI, run Release tag by hand.** Actions → Release tag → Run workflow on `main`, or `gh workflow run release-tag.yml -R mmogr/gglib`. It does what CI's `release` job does with `main` as it is now (the tag itself with the App's token, as always: `GITHUB_TOKEN` may create a ref only at the run's own commit, and the bump commit is behind `main` as soon as anything else has merged), then starts the Release PR workflow, so the next candidate's pull request follows. Nothing has tested that tree: the CI run on the merge, when it finishes, finds the tag and releases nothing twice, and if it fails the release is already out. A maintainer's shortcut, not the path.
- **Each build is installed and asked a question before anything is published.** `release.yml`'s `smoke` job, one leg per desktop target, installs the built release as a user does (on Windows the NSIS installer with `/S`, on macOS the `.dmg`'s app, on Linux the CLI's and the app's `.deb` with apt), checks `gglib --version` of that install and of the CLI archive, installs the pinned llama.cpp with that gglib into a data folder of the job's own, adds tinygemma3 from the pinned test models, runs `gglib up`, sends one chat request to its endpoint, stops the daemon and fails on a gglib, llama-server or sd-server process or a lock left behind; then it uninstalls. On Windows the installer is first run again over a running service, and the uninstall runs over one too: Windows will not replace or delete the running `gglib.exe`, so the installer must stop the service first (`src-tauri/windows/installer-hooks.nsh`). The install fails the leg if it exits non-zero or leaves a gglib process or lock behind; it is the same build, so it shows the service was stopped and `gglib.exe` free to replace, not that the file was replaced. The uninstall fails it if the install folder stays, or a gglib process or a lock in the data folder is left (`uninstall.exe` returns at once, so its exit code says nothing). On Windows it also reads the user's own `PATH` from the registry (`HKCU\Environment`, unexpanded), where a new terminal's `PATH` comes from: the install must have added its folder exactly once and kept every other entry, and the uninstall must have given the value back as it was. `publish` waits for every leg, for a candidate and a stable version alike: a stable version is built again from its own tag, so its bytes are not the candidate's. A failed leg publishes nothing. Its `smoke-<target>` artifact holds each command's output, the request and the reply, and gglib's logs; once the cause is fixed, or found to be the runner's, re-run the failed jobs. `scripts/release_smoke.py` holds the steps and the per-OS table. A check that waits on a change not yet merged can be listed in the table's `pending` for its OS: its failure is then a warning. None is listed, and each leg's summary says so.
- **A failed build is re-run with the same tag.** `gh workflow run release.yml --ref main -f tag=vX.Y.Z-rc.N` builds the tag again and replaces the release's assets as a whole. If the `release` job itself failed after the tag, re-run the CI run's failed jobs: the re-run meets its own tag on the bump commit and carries on, making the release if it is missing, dispatching the build again and marking the release PR `autorelease: tagged`. (By hand, the same three: `gh release create vX.Y.Z-rc.N --title "Release vX.Y.Z-rc.N" --generate-notes --verify-tag --prerelease`, the dispatch above; and swapping the merged release PR's `autorelease: pending` label for `autorelease: tagged`, without which `release-please.yml` stops updating the release PR.) A promotion that tagged and then failed is finished the same way, without `--prerelease` and with `--notes-start-tag` naming the last stable version before it; its own error says so, and there is no release PR to relabel.

- **A release run says what it did on its own page.** The `release` job's summary names the version and the commit it tagged, and links the GitHub release, the Release workflow the build was dispatched to and the release PR it marked as tagged; for a stable version it also says whether `stable` holds it. A run that found the version tagged already says so, in `check-version` or, where another run made the tag meanwhile, in `create-release`; a version a guard refuses is in that step's error and in no summary. `release-please.yml`'s summary names the release PR and the version it proposes, or says that none is open. A run of `release.yml` is named for its tag in the run list, `Release vX.Y.Z-rc.N`, or `Test run of <ref>`; its first job's summary gives the version, the commit, each target, the Rust toolchain, the engine pins and where the files go, and `publish`'s lists each file it attached with its size and the start of its hash, with `SHA256SUMS` whole under a fold.
- **Merged work collects in the release PR.** After each CI run on `main` passes, `release-please.yml` brings a standing pull request titled `chore(main): release X.Y.Z-rc.N` up to date (a maintenance line has one of its own, `chore(release/X.Y.x): release X.Y.Z-rc.N`; see below). release-please works out the version from the commit types since the last release, writes it into `Cargo.toml`, `package.json` and `.release-please-manifest.json`, and adds the new commits to `CHANGELOG.md`; a second commit moves the workspace's versions in both lockfiles. Never edit the release PR or `CHANGELOG.md` by hand: the next green CI run on the branch rewrites the PR from it.
- **Merge the release PR only while `Release PR Current` passes.** `main` merges any other PR that is behind it, and the check (`release-pr-current.yml`) passes on every other PR at once. On the release PR it passes only when the PR holds its branch's latest commit: merged behind, the release would ship the commits the PR has not seen with no line in `CHANGELOG.md`, and release-please never lists them later, because they sit before the release's tag. Each push to `main` runs the check again on the open release PR, so it fails from a merge until `release-please.yml` has rebuilt the PR, after that merge's CI run passes. Wait for the rebuild, and never press **Update branch**: it brings the commits in without their lines in `CHANGELOG.md`, and the check, which reads commits, then passes. A line's release PR is held to its line the same way once the line holds `release-pr-current.yml`: a line runs the workflow as the line holds it.
- **Merging the release PR ships a release candidate.** CI tags `vX.Y.Z-rc.N` and makes a GitHub prerelease, and `release.yml` attaches its assets; apt, Homebrew and the docs are left alone. The release PR never merges itself.
- **The commit types choose the version.** Inside a cycle, each merge that adds to the changelog moves the release PR to the next `rc.N`. From a stable version, a `feat` or a `!` starts the next minor's `rc.1` (0.29.0 → 0.30.0-rc.1), except that once 1.0.0 has shipped a `!` starts the next major's (1.2.0 → 2.0.0-rc.1), and a `fix`, `perf` or `docs` without one the next patch's (0.29.1-rc.1). Every conventional type adds to the changelog: `feat`, `fix`, `perf` and `docs` under their own headings, and `refactor`, `test`, `ci`, `chore`, `build`, `style` and `revert` under "Internal". A title that is not conventional adds nothing, and so opens no candidate: write one. A candidate ships exactly what `main` holds, so nothing that changes the tree is left out of the record.
- **The commit subject is the changelog line.** release-please lists each merged commit's subject under its type's heading, and a breaking one under breaking changes too, so the PR title (the squash commit's subject) is written for someone reading the changelog. A `!` means the change breaks something on [the promise page](docs/compatibility.md), such as a line it deletes from `crates/gglib-cli/tests/promised_surface.txt` that is not marked `(not covered)`; until 1.0.0 it still starts the next minor, and from then on the next major.
- **`release-please.yml` puts release-please's version right where it is wrong.** Before it touches the release PR it asks release-please what it would propose (a dry run of the pinned CLI in `scripts/release-please`), and `scripts/release_lines.py choose` keeps that version unless the release lines refuse it. Each case it refuses has one right answer, and the release PR is made to propose that answer with nothing to do by hand. After a promotion: Promote tags the stable version from the candidate's commit, not from the branch, so release-please still counts the candidate as the last release and proposes its `rc.N+1`; the release PR proposes the next minor's `rc.1` instead when a `feat` or a `!` came in since, and the next patch's otherwise. On a line, the next patch's. A `feat` or a `!` merged while `main` is a patch candidate, such as 0.29.1-rc.1, makes release-please propose the stable 0.30.0, and the release PR proposes 0.30.0-rc.1. And once a maintenance line is cut for a version, fixes alone on `main` would propose that version's next patch, which is the line's to cut, so the release PR proposes the next minor's `rc.1`. Once 1.0.0 has shipped, a `!` on `main` makes the release PR propose the next major's `rc.1`, whatever release-please or a `Release-As:` line proposed, unless `main` is in that major's candidates already; a breaking change never ships in a minor or a patch. And a version's first candidate is always `rc.1`. Whether a `feat` or a `!` came in is read from the dry run's changelog headings, which is release-please's own reading of the commits. The Release PR run notes each version it forces. A proposal it cannot put right, such as a `feat` cherry-picked onto a line, fails the run before the release PR changes, and says what to do.
- **`Release-As:` still overrides the version.** A line `Release-As: X.Y.Z-rc.N` at the end of a merged commit's message (the squash merge box lets you add it) makes the release PR propose that version, when the release lines accept it (from 1.0.0 on, a `!` still takes the next major). 1.0.0 itself comes only this way, from `Release-As: 1.0.0-rc.1`, since before it a `!` starts the next minor. Otherwise it is never needed; use it to skip ahead, such as starting the next minor's candidates before any `feat` has merged.
- **Run Promote once the candidate has released, whenever that is.** Actions → Promote → Run workflow, or `gh workflow run promote.yml -R mmogr/gglib`, with the candidate's tag, or blank for the newest when one version alone has candidates out (with `main`'s and a line's both waiting, blank is refused and both are named; a candidate left behind below the newest stable, as `v0.32.1-rc.1` and `v0.33.1-rc.1` were, is not waiting). It checks out the candidate's tag, turns `X.Y.Z-rc.N` into `X.Y.Z` there, heads that tree's `CHANGELOG.md` with the stable version, and commits the result on top of the candidate's commit; `scripts/check_rc_promotion.sh` checks that nothing but the version changed. It pushes that commit as the tag `vX.Y.Z`, makes the GitHub release with notes since the stable version before it, and dispatches `release.yml`; each stable channel waits for its approval there. Nothing lands on the candidate's branch, so merging while a candidate is out costs nothing, and the code that ships is the candidate that was tried. Last, and whenever the tag was pushed, it moves the branch `stable` to that commit, which is what `make setup-stable` and `git clone --branch stable` build. The commit has a second parent for this, where `stable` was (the stable version before it, unless the move to that one was refused and it never reached the branch), so the move is a fast-forward; a line's patch descends from it already, when `stable` is at the tag the line was cut from, and stays a plain commit. The ruleset `stable` lets only the App, or an admin, move the branch. If that push is refused the release is out all the same, and the run's error names the push that finishes it: `git fetch origin --tags && git push origin refs/tags/vX.Y.Z:refs/heads/stable`. The candidate's branch's `CHANGELOG.md` carries no heading for the stable version: the tag's copy and the release page do. With `dry_run` it makes and checks the promotion and tags, releases and builds nothing. A version below the newest stable is never promoted: apt, dnf, pacman, the AUR, Homebrew and the docs site each carry one version, and `release.yml` would replace the newer with the older.

#### Maintenance lines

A stable version's fixes ship without the next minor. Say `main` is on `0.30.0-rc.2` with breaking changes merged, and `v0.29.0` needs a fix: the fix goes out as `0.29.1` from a **maintenance line**, the branch `release/0.29.x`, and `0.30.0` ships when it is ready. A line runs the same machinery as `main`: its own release PR, `chore(release/0.29.x): release 0.29.1-rc.1`, CI's `release` job tagging the candidate, and Promote. Only the newest stable line is maintained, and Promote refuses a version below the newest stable (above), so when `0.30.0` ships the `0.29.x` line is done.

- **A line is cut from the stable version's tag, never from `main`.** The commit that reads `0.29.0` is the one Promote made on top of the candidate, and it is not on `main`. Cut from `v0.29.0`, the line's `Cargo.toml`, manifest and `CHANGELOG.md` already read `0.29.0`, release-please finds that tag on the line's first commit, counts the cherry-picks since it, and proposes `0.29.1-rc.1` with no `Release-As:` line. Cut it when the first fix is wanted, not before: Actions → Cut a maintenance line → Run workflow with the tag, or `gh workflow run cut-release-branch.yml -R mmogr/gglib -f stable=vX.Y.Z` (`dry_run` checks and creates nothing). It refuses a candidate, a version with a newer patch, a version below the newest stable and a tag whose own workflows predate lines, then creates `release/X.Y.x` at the tag and the labels `backport: X.Y.x` and `no-backport`. Should the `release/**` ruleset refuse the App the branch, an admin pushes it: `git fetch origin --tags && git push origin refs/tags/vX.Y.Z:refs/heads/release/X.Y.x`. That ruleset holds the line to `main`'s rules: a pull request, `CI Success` and `Label Check`, no force-push, no deletion; it does not require checks on creation, since the tag's commit has had no CI run.
- **A line runs `ci.yml` and `release-tag.yml` as the line holds them.** A push runs the pushed branch's workflow files, and `ci.yml` calls `release-tag.yml` by path, so a line cut from a tag older than a change to either does not have the change. Every stable version from `0.30.0` on carries the files that know about lines; `0.29.0` does not, so a `release/0.29.x` would first need those files backported. `release-please.yml` (after CI, as `main` holds it), `promote.yml` and `release.yml` (dispatched on `main`) always run from `main`, whichever branch the candidate came from.
- **A fix lands on `main` first, then on the line, by a label.** `main` is where nothing gets lost. Put `backport: X.Y.x` on the `main` pull request, before or after it merges, and `backport.yml` cherry-picks the merge commit with `-x` onto `backport/<n>-X.Y.x` and opens a pull request into the line with the fix's own title (so the line's release PR counts it), the source's labels and `automated`, then links it from the source. CI runs on it; merge it like any other. A cherry-pick that conflicts is not resolved by the bot: it comments the commands on the source pull request and fails, and `gh workflow run backport.yml -f pr=<n> -f line=X.Y.x` runs one backport again by hand. `-x` leaves `(cherry picked from commit <sha>)` in the message, which is how `git log v0.29.1 --grep='cherry picked from commit <sha>'` later answers whether a fix shipped there. A fix that `main`'s later changes made unportable is written again for the line, in a pull request straight into it, with the `main` pull request named in its body. A fix that stays on `main` takes `no-backport`, which is what the reminder on every fix asks for while a line exists.
- **Only `fix:`, `perf:`, `docs:` and security fixes go to a line.** A `feat` or a `!` cherry-picked there makes release-please propose the next minor, `0.30.0-rc.1` (from 1.0.0 on, a `!` the next major), and `release-please.yml` refuses the line's release PR outright, naming the merge to revert: a feature does not belong on a line. A dependency bump goes there only as part of a fix that needs it, re-locked on the line.
- **The line's release PR is merged like `main`'s, and its candidate promoted by name.** After CI passes on the line, `release-please.yml` brings `chore(release/0.29.x): release 0.29.1-rc.1` up to date; merging it has CI tag and build `v0.29.1-rc.1`; Promote with `candidate: v0.29.1-rc.1` ships `v0.29.1` to every stable channel. The next fix backported there makes the line's release PR propose `0.29.2-rc.1` by itself, as `main`'s moves on after a promotion. `main`'s `CHANGELOG.md` never lists `0.29.1`: the fix is listed under the `0.30.0` candidate it also went into. The line's `CHANGELOG.md`, which starts at the `0.29.0` heading, lists the patch, and so does the release page.
- **What is where is a tag question.** `git log v0.29.0..v0.29.1 --oneline` is what the stable's users got; `git log v0.29.1..main --oneline`, or `main`'s release PR body, is what they have not; `git tag --contains <sha>` is where a commit shipped.
- **Retiring a line.** When the next minor is promoted, the line is done: Promote refuses anything below the newest stable, so it cannot ship again by mistake. Delete the branch and its `backport: X.Y.x` label; the tags keep its history.

---

## CI Pipeline

`.github/workflows/ci.yml` runs on every pull request into `main` or a maintenance line `release/X.Y.x`, and every push to either. On `main` it also runs every night, and when started by hand, with every job: that run saves the macOS and Windows Rust caches pull requests restore. Every PR must pass the jobs below; they are not advisory. The macOS and Windows jobs run only when `scope` says the change can reach them, and every Linux job runs on every change. `CI Success` fails if any job failed or was cancelled, or was skipped while its `scope` output said it should run. Its errors name the jobs that went wrong first, then a cross-OS job skipped because `clippy` did not succeed, with `clippy` as the cause. A cancelled job ran past its `timeout-minutes` or was replaced by a newer run. They start in parallel, except the jobs `scope` decides, which wait for it, the three cross-OS jobs, which also wait for `clippy`, and `test-browser`, which waits for `playwright-image`. A newer push to a pull request cancels that pull request's older run, so on a commit that is no longer the pull request's head a cancelled run, with `CI Success` failed, is expected.

| Job | Runs | What it enforces |
|---|---|---|
| `fmt` | `cargo fmt --all -- --check` | Consistent code style |
| `quality` | `npm run lint -- --max-warnings 0`, `npm run typecheck` | The ESLint rules, warnings included; TypeScript types |
| `boundaries` | `make boundaries`, which is `check_boundaries.sh` and the `check_readmes.sh --strict` it runs, then `check_phone_closure.sh` over the `Makefile`'s `PHONE_CRATES`; `make unused-deps`, which is `cargo shear --deny-warnings` | What [Crate Boundaries](#crate-boundaries) says `check_boundaries.sh` and `check_phone_closure.sh` reject or allow-list; the `gglib-bootstrap` source guard; README coverage; no dependency a crate declares and none of its targets uses (see [Unused dependencies](#unused-dependencies)) |
| `enforcement` | `make enforce` | The repository rules that neither the compiler nor a linter checks. The `enforce` recipe in the `Makefile` is the only list of them, and each script's header says what it rejects. Among them, `check_workflow_yaml.sh` runs actionlint, with shellcheck over every `run:` script, which the job installs; locally, `brew install actionlint shellcheck`, or the check skips them with a warning |
| `adr-readings` | `make adr-readings`, which is `scripts/check_adr_readings.sh` | Each reading an ADR's criterion names in `contracts/upstream/llama/observed.json` matches its approval in `approvals.json` (written by a `/approve` comment, see [The engine pins](#the-engine-pins)), and each quoted criterion is still in its ADR under `docs/adr/`. It reads only those committed files and starts no engine |
| `test` | `cargo metadata --locked`, `npm run build`, `cargo test --no-fail-fast`, `scripts/split_test_output.py` | `Cargo.lock` is current; the Rust tests and doctests pass; the per-crate test output the badges read, from a run that ran doctests |
| `bindings` | `make bindings-check` | The committed TypeScript bindings are what the Rust types generate |
| `rustdoc` | `scripts/doc_workspace.py -- --document-private-items --exclude gglib-app`, with `RUSTDOCFLAGS=-D warnings`, then `scripts/check_doc_links.py target/doc` | No rustdoc warning, and every link on each crate's front page (its README) is a URL or a file in the docs |
| `test-frontend` | `npm run deadcode`, `npm run test:run` | No TypeScript file that nothing imports, and no unused or undeclared dependency; the frontend tests pass |
| `playwright-image` | `jq` over `package-lock.json` | The lockfile locks `playwright` at a version x.y.z, which names the image `test-browser` runs in, `mcr.microsoft.com/playwright:v<version>-noble`. Read rather than written in `ci.yml`, so a Dependabot bump of `playwright` moves the image with it |
| `test-browser` | `npm run test:browser`, in the image `playwright-image` names, which carries Chromium, WebKit and their system libraries, so nothing is installed by apt or downloaded | The browser-engine tests in `tests/ts/browser/` pass in Chromium and WebKit, the versions the locked Playwright pins. `browser-edge.yml` runs them in Microsoft Edge on Windows weekly, and when run by hand |
| `clippy` | `npm run build`, then `cargo clippy --all-targets --all-features -- -D warnings` | No Clippy warning on Linux |
| `cli-cross-os` | `cargo test -p gglib-cli --no-run` on Linux, macOS and Windows; on Windows, `scripts/check_pe_imports.py` on the `gglib.exe` it built; on each, `gglib-runtime`'s ignored tests against the pinned engines, and the llama-server recording, report-only; on macOS, the in-process engine's recording against the `llama-xcframework` action's framework, report-only | `gglib-cli` and its tests compile on each; the Windows `gglib.exe` imports no DLL of the Visual C++ Redistributable, so a machine without it starts it (`release.yml` checks the shipped `gglib.exe` and `gglib-gui.exe` the same way); every flag gglib passes is one the pinned engines take. The recordings' differences from `contracts/upstream/` show in the step summary without failing the job (see [The engine pins](#the-engine-pins)). When `scope`'s `cross_os` is true |
| `clippy-cross-os` | `npm run build`, then `cargo clippy --all-targets --all-features -- -D warnings` on macOS and Windows | No Clippy warning on either, including in code only that OS compiles. When `scope`'s `cross_os` is true |
| `test-cross-os` | `npm run build`, `cargo test --no-run --message-format=json-render-diagnostics`, `cargo test --no-fail-fast`, then `scripts/known_failures.py check`, on macOS and Windows | The Rust tests and doctests fail on each OS exactly as its list in `scripts/known-failures/` says. A failure that is not listed fails the job; so does a listed test that passes, is ignored or is gone, and a test binary that printed no result (see [Known failures on macOS and Windows](#known-failures-on-macos-and-windows)). When `scope`'s `cross_os` is true |
| `ios-check` | `make ios-check`, which is `cargo check --locked --target aarch64-apple-ios` over the `Makefile`'s `PHONE_CRATES`, on macOS; `rust-toolchain.toml` installs the target | The crates a phone build compiles compile for iOS (see [Crate Boundaries](#crate-boundaries)). When `scope`'s `ios` is true |
| `scope` | `scripts/ci_scope.py` on Linux, comparing a pull request with its base and a push with the commit `main` was at before it; it runs `scripts/apple/ffi-inputs-changed.sh`. The nightly run, and one started by hand, compare nothing, and every job runs | Which macOS and Windows jobs the change can reach. `cross_os`: on a pull request, a change to any path outside the ones the script lists as unable to reach a Rust build; on `main`, a change to `Cargo.lock`, `rust-toolchain.toml` or `.cargo/config.toml`, the files the Rust caches' keys hash, so the cross-OS caches are saved for the lockfile and build settings pull requests restore, or any such change pushed without a pull request. `ios`: the same paths. `apple`: the change reaches `ffi-apple`'s inputs, which are the workspace crates in `gglib-ffi`'s dependency closure as `cargo tree` reads it, `crates/build_common.rs`, `scripts/llama_pin.sh`, the `llama-xcframework` action, the `pinned-engines` action and its list of test models, the `rust-prelude` action, the root manifests and lockfile, `rust-toolchain.toml`, the `Makefile`, `scripts/apple/` and `ci.yml`. A change that only moves the version, as a release pull request does, reaches none |
| `ffi-apple` | The `llama-xcframework` action, then `make ffi-xcframework-fast`, `make ffi-binding-check`, `make ffi-smoke` with the recorder's tiny models fetched, on macOS with the runner's default Xcode. When `scope`'s `apple` is true | `GglibFFI.xcframework` builds, and each of its three slices is a dynamic framework for the platform it claims, linking `llama.framework` and no run path of its own; the committed Swift binding is what the library generates; that binding compiles in Swift 6 language mode and calls the macOS slice, whose served engine streams a reply from tinygemma3 carrying the context its watch reports (see [The Swift framework](#the-swift-framework)) |
| `phone-llama` | The `llama-xcframework` action, on macOS: it restores the `llama.xcframework` cached for the pin, the runner's Xcode and the build script, or builds it with `scripts/apple/build-llama-xcframework.sh`, then runs `scripts/apple/check-llama-xcframework.sh`. Then `make engine-llama-test` and `make engine-llama-clippy` against that framework, with the recorder's tiny models fetched by the `pinned-engines` action | llama.cpp's own `llama.xcframework` builds at the pin with the runner's Xcode, with the iPhone, simulator and Mac slices, each exporting the `llama.h` functions the phone engine calls; the phone engine's C shim compiles against that `llama.h`; its decoder loads stories260K and tinygemma3 on the Mac's slice, streams a greedy reply whose counts and cached prefix are right, stops within a step when aborted and frees what a stopped load read; no Clippy warning in it for the Mac, the iPhone or its simulator (see [The engine pins](#the-engine-pins)). When `scope`'s `apple` is true |

A failed gate in `boundaries`, `enforcement` or `bindings` leaves an annotation on the run's page and on the pull request: each of those jobs runs its `make` target through `scripts/annotate_failure.py`, which passes the check's output and status on and, when it fails, prints the end of that output as one `::error`: the lines that are not blank among its last 20. A stale `bindings` check also writes the diff to commit to its job summary.

`boundaries` also draws what a change does to the crate graph (`scripts/boundary_card.py`). Its job summary is one line when no dependency between workspace crates changed. When one was added or removed, a crate was added, removed or moved to another layer, or a dependency points up a layer, it is a diagram of the crates around the change, an added edge green and a forbidden one red, with the same picture as text beneath; a change to the script, to `crate_list.py` or to `crates/layers.toml` draws it too. An added dependency is annotated on its manifest line, so the diff says the graph changed, and every dependency that points up a layer is annotated as an error.

A job installs a system package through the `apt-packages` action and nowhere else: `apt-packages:` on the `rust-prelude` action, or the action itself with `packages:`. With a cache entry for the runner's system and the packages asked for, it installs them with nothing downloaded. Without one it downloads, and each mirror on the runner's own list gets a time budget before the next is tried, so a slow mirror costs minutes, not the job; no mirror is named in the repository, and [`scripts/apt_packages.py`](scripts/apt_packages.py) says how. Only a run on `main` saves an entry, as for the Rust caches, and `cache-prune` keeps the newest two per package list. A job asks only for what it builds against: GTK and WebKit are `gglib-app`'s, so `bindings` and `rustdoc`, which leave `gglib-app` out, ask for none. `make enforce` fails a workflow or an action that runs `apt-get install` or `playwright install --with-deps` itself (`scripts/check_system_packages.sh`), and `apt-packages.yml` runs the action on the runners whenever it changes.

A run's page says what its jobs found, in the job summaries under its graph. `CI Success` writes its verdict (`scripts/ci_verdict.py`): one line when every job did what its scope says, with the jobs `scope` skipped and the output that skipped each, and the jobs that did not, first, when any did not. `test` and each `test-cross-os` leg write the Rust run's counts (`scripts/test_summary.py`): `test` names each failing test and each test binary with no result, and a `test-cross-os` leg says whether its run fails as its list says, and each way it does not. `test-frontend` and `test-browser` write Vitest's own report. A card is one line on a green run with its table folded. The Rust card is written by a step of its own, which cannot fail its job and does not run in a cancelled one.

`clippy` runs cargo through `scripts/clippy_report.py`, which prints what cargo would and exits with its status. A finding is annotated on its line, so it shows in a pull request's "Files changed" where the line is part of the diff, and the job summary lists the findings, those on lines the change touches first and 50 at most. GitHub shows 10 annotations of a level from one step, so the summary is the fuller list. Under `-D warnings` cargo checks no target that depends on one that failed, so a red run lists what failed first.

When a CI or Coverage run on `main` completes, `badges.yml` downloads its artifacts and pushes badge JSON to the `badges` branch, where the shields.io badges in crate READMEs read it.

Coverage is measured on every push to `main` with `cargo-llvm-cov` and feeds into the same badge pipeline.

Docs are deployed to GitHub Pages by `release.yml`'s `deploy-docs` job, for each release that is not a prerelease.

---

## Issue & PR Labeling

Every issue needs at least one label from each of four categories: `component:`, `priority:`, `size:`, and `type:`. A PR needs the first three. Most of this is automated — the manual part is smaller than it looks.

### On issues

A new issue is a sentence, not a form to fill in. GitHub's "New Issue" form (`.github/ISSUE_TEMPLATE/issue.yml`) is one box of free text, for what happened or what is wanted, and `gh issue create` and the API ask for nothing more. A reporter is asked for no label, and nobody filing an issue is asked for a priority or a size.

Each category comes from somewhere else:

- **`type:`** from the issue's own words when it is opened, from a reply, or by hand.
- **`component:`** the same three ways.
- **`priority:` and `size:`** from someone with write access, once the code has been read: by hand, or with a reply. They are never read from an issue's words, since each is an estimate.
- **`platform:`**, which is not required, the same three ways as `type:` and `component:`.

`issue-labels.yml` holds every issue to all four. It applies `status: needs-triage` while any is missing and removes it once none is, so a new issue carries it until its priority and size are set. `is:issue is:open label:"status: needs-triage"` is the worklist of issues still to be read and estimated. A fix cannot merge ahead of that: a PR titled `fix(…):` closes an issue that carries all four ([On PRs](#on-prs)), so a bug's `priority:` and `size:` are set before its fix passes `Label Check`.

**What an issue's own words set.** When an issue is opened, `issue-labels.yml` reads its title and description:

- **`type:` and `component:` from a conventional title.** `fix(cli): …` gets `type: bug` and `component: cli`. A scope that is not the name of a `component:` label is not guessed, and a title with several scopes has none of them applied.
- **`component:` from the repository paths the description names**, through the path table the PR check reads (`.github/scripts/component-paths.cjs`), when it names at least two paths and all are in one component.
- **`platform:` when the title names Windows or macOS** and no other platform.

A label is applied only when the words point at exactly one. Otherwise the candidates are listed in the issue's triage comment and nothing is applied. A category that already has a label is left alone, so a label set by hand wins, and nothing is ever removed. The triage comment says what was set and from what, what is still missing, and that `status: needs-triage` clears once all four categories are present; it is removed when they are. An issue whose title is a plain sentence and whose description names no paths gets nothing from its words: its comment lists all four as missing and shows the reply that adds one.

The rules are in `.github/scripts/issue-words.cjs`. `scripts/backtest_issue_labels.mjs` measures each of them against the labels the repository's issues ended with, and a rule that is wrong more than rarely only suggests: `test:` and `ci:` titles, the scopes `ci` and `gui`, a single path, and Linux in a title are listed as candidates for that reason.

**A reply can add a label.** A comment on an issue with a line that is `/label <label name>`, such as `/label component: cli`, adds that label. Anyone can give an issue its first `component:`, `type:` or `platform:` label this way: a reply from someone without write access fills a category that has no label, with one label, and is ignored for a category that has one, the rule `issue-labels.yml` itself follows when it reads an issue's words. Someone with write access (the repository's owner, a member or a collaborator, as GitHub reports the comment's author) can add any label of those three categories beside what is there, and `priority:` and `size:` labels. The line is the command and nothing else, outside a code block and a quotation, and the name is matched against the repository's labels whatever its letter case. A label that does not exist, one outside those five categories and one the commenter may not set are ignored without a word, as is the same line on a pull request. A comment that was acted on gets a thumbs-up, and the triage comment is rewritten to what is still missing, or removed when nothing is. A reply only adds a label; taking one off is done by hand.

**Epics:** `type: epic` is for an issue that itself tracks multi-phase work. Set it by hand, or with the reply `/label type: epic`. Don't invent a new label per phase — use GitHub's native sub-issues (the "Create sub-issue" button on the epic) to link and order the phases. It gives the epic a live progress checklist for free and has no ceiling on phase count, unlike a per-letter label scheme.

### On PRs

`label-check.yml`'s `enrich` job does three things automatically, before the label check even runs:

- **Inherits `component:`/`priority:`/`type:`** from any issue the PR closes (`Closes #N`, `Fixes #N`, `Resolves #N`, with the number also written as `mmogr/gglib#N` or the issue's URL; a URL with no keyword closes nothing) — skipping any category the PR already carries, so a deliberate override always wins.
- **Auto-applies `component:`** from changed file paths, but only when the touch maps to exactly one component. Backtesting showed this is reliable when unambiguous (~68% match) and wrong most of the time when several components are touched (~63% over-labelled) — so an ambiguous touch gets a comment listing the candidates instead of a guess.
- **Never auto-applies `size:`.** Backtested against 318 merged PRs: line count predicts this repo's `size:` labels only ~49–55% of the time, because `size:` is an hours/days estimate and effort doesn't track diff volume (a 3000-line lockfile-churn PR can be `xs`; a 90-line dead-CSS removal can be `l`, because the work was figuring out what was safe to delete). Instead, the PR gets a comment with the measured diff size and the historical label distribution for PRs of that size, and a human picks.

Two rules apply to a fix:

- **A fix has an issue first.** A PR titled `fix(…):` closes an issue with `Closes #N`, `Fixes #N` or `Resolves #N` (a bare issue URL closes nothing, so it doesn't count), and that issue carries all four categories. Until it does, the assist comment asks for it and `Label Check` fails. The issues are the per-component record of what breaks. A fix with no issue on purpose takes the `no-issue` label instead. A PR exempt from the labels (a bot's, one labelled `automated` or `version-bump`, or one titled `chore(deps):` or `fix(deps):`) is exempt from this too.
- **A fix PR carries `type: bug`**, inherited from its issue like `component:` and `priority:`. There is no `type: fix` label.

And one reminder, while a [maintenance line](#maintenance-lines) exists: a fix says whether it goes there. `backport: X.Y.x` has it cherry-picked onto `release/X.Y.x` when it merges; `no-backport` says it stays on `main`. With neither, the assist comment asks and `Label Check` warns, and nothing fails: most fixes stay on `main`.

In practice: if your PR closes a fully-labelled issue, you'll rarely touch labels on the PR at all — everything but `size:` inherits automatically. `Label Check`'s failure message says exactly which category is missing and why it wasn't auto-filled, or what a fix's issue still lacks. `main`'s ruleset, ggRules (id 11292806), requires `CI Success` and `Label Check`, and the `release/**` ruleset requires the same of a line.

`scripts/backtest_label_heuristics.sh` reproduces the accuracy numbers above against current PR history, if the taxonomy or crate layout changes enough to warrant re-checking them.

---

## Pull Request Checklist

Before requesting review, confirm each item:

- [ ] `make pre-commit` passes locally: the Rust, frontend, architecture, bindings and rustdoc checks. It leaves out seven CI jobs: `test-browser`, which is `npm run test:browser` after `npx playwright install chromium webkit`; the three cross-OS jobs, which run only in CI; `ios-check`, which `make ios-check` runs on macOS with Xcode; `ffi-apple`, which is `make ffi-xcframework-fast ffi-binding-check ffi-smoke` on macOS with Xcode; and `phone-llama`, which `make phone-llama engine-llama-test engine-llama-clippy` runs on macOS with Xcode and CMake.
- [ ] A new doc example compiles and passes as a doctest (`cargo test --doc` runs them alone).
- [ ] Any new public type or enum has `///` doc comments on all items.
- [ ] Any architectural change is documented with its module: in the README of a directory module, in the `//!` block of a single-file module. ASCII architecture diagrams belong in crate READMEs; prose API documentation does not.
- [ ] A new or changed comment says what is true now: the invariant, at most one link, no history ([Comments say what is true now](#comments-say-what-is-true-now)).
- [ ] An accepted ADR changes only as [How an accepted ADR changes](#how-an-accepted-adr-changes) allows: a reading or bookkeeping goes to its `log-NNNN.md`, a change to part of it is a dated amendment, and a replacement of its decision is a new ADR.
- [ ] Subprocess I/O is captured with `Stdio::piped()` and read on an OS thread, not a Tokio task.
- [ ] Environment variable merging uses read-then-append, not a bare `.env()` that overwrites.
- [ ] Any feature gated behind `#[cfg(feature = "...")]` is declared correctly in all consuming `Cargo.toml` files.
- [ ] If the change adds a new long-running operation: for Tier 1 (runtime behaviour), all three surfaces (CLI, Axum, Tauri) are wired up in this PR; for Tier 2 (management/inspection), the CLI is wired and the surface gap is tracked in a linked issue.
- [ ] `Cargo.lock` is up to date and committed.
- [ ] No crate has gained a dependency on a crate in a higher layer.
- [ ] A PR based on another PR's branch is joined to it in a GitHub stack ([Stacked pull requests](#stacked-pull-requests)).
