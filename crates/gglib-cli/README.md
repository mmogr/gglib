# gglib-cli

<!-- crate-header:start -->
![Tests](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-cli-tests.json) ![Coverage](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-cli-coverage.json) ![LOC](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-cli-loc.json) ![Complexity](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-cli-complexity.json)

Layer: **adapter** · [workspace diagram](../README.md#architecture-overview)
<!-- crate-header:end -->

<!-- module-docs:start -->

Command-line interface for gglib — the primary user-facing CLI application.

`gglib up` lives here: one command from a clean machine to a working endpoint.
Every command is a thin client of the daemon that owns the runtime — this crate
renders and asks, it never spawns llama-server itself.

## Architecture

This crate is in the **Adapter Layer** — it wires together all infrastructure crates and exposes them via CLI commands.

## Internal Structure

```text
┌───────────────────────────────────────────────────────────────────────────────────────┐
│                                gglib-cli                                              │
├───────────────────────────────────────────────────────────────────────────────────────┤
│                                                                                       │
│  ┌───────────────┐     ┌───────────────┐     ┌───────────────┐     ┌───────────────┐  │
│  │    main.rs    │     │   parser.rs   │     │  dispatch.rs  │     │   handlers/   │  │
│  │    Entry pt   │ ──► │    clap CLI   │ ──► │  Routes each  │ ──► │    Command    │  │
│  │               │     │    parsing    │     │    command    │     │    handlers   │  │
│  └───────────────┘     └───────────────┘     └───────────────┘     └───────────────┘  │
│                                                                                       │
│  ┌───────────────┐     ┌───────────────┐     ┌───────────────┐     ┌───────────────┐  │
│  │  commands.rs  │     │   target.rs   │     │  bootstrap.rs │     │ daemon_client/│  │
│  │    Commands   │     │ Which machine │     │    DI setup   │     │  Daemon probe │  │
│  │      enum     │     │   (--remote)  │     │    & wiring   │     │  & HTTP calls │  │
│  └───────────────┘     └───────────────┘     └───────────────┘     └───────────────┘  │
│                                                                                       │
│  ┌───────────────┐     ┌───────────────┐                                              │
│  │ presentation/ │     │     utils/    │                                              │
│  │   Table fmt   │     │    Helpers    │                                              │
│  │    & output   │     │               │                                              │
│  └───────────────┘     └───────────────┘                                              │
│                                                                                       │
│  ┌─────────────────────────────────────────────────────────────────────────────────┐  │
│  │                              *_commands.rs modules                              │  │
│  │   llama_commands │ config_commands │ model_commands │ mcp_commands │ ...        │  │
│  └─────────────────────────────────────────────────────────────────────────────────┘  │
│                                                                                       │
└───────────────────────────────────────────────────────────────────────────────────────┘
```

**Module Descriptions:**
- **`bootstrap.rs`** — Dependency injection and service wiring
- **`commands.rs`** — The `Commands` enum, the top-level subcommands
- **`dispatch.rs`** — Routes each parsed command to its handler; help, `completions` and `config paths` before the library is opened, as they read nothing from it
- **`target.rs`** — Which machine a command is for: this one, or the paired one under `--remote`
- **`remote_flag.rs`** — `--remote` itself: declared on each command that reaches the paired machine (ADR 0028), and the sentence a command that does not take it answers with
- **`daemon_client/`** — The CLI's side of the daemon: probe, auto-launch, and typed calls to its management API
- **`config_commands/`** — Configuration management commands
- **`llama_commands.rs`** — llama.cpp's install, status, uninstall and detect command definitions
- **`sd_commands.rs`** — stable-diffusion.cpp (the image runtime) command definitions
- **`parser.rs`** — Clap-based CLI argument parsing
- **`handlers/`** — Individual command handler implementations
- **`presentation/`** — Table formatting and output helpers
- **`utils/`** — CLI-specific utility functions

## Commands

| Command | Description |
|---------|-------------|
| `up [-y] [--model <id\|name>] [-p PORT]` | Go from nothing to a working OpenAI-compatible endpoint: install llama.cpp and the image runtime when missing, recommend and download a model that fits, start the proxy, send one request through it, and print the client configuration; safe to re-run |
| `model add <path>` | Add a GGUF model to the library; `--component <role>=<path>` links an image model's component as it is added |
| `model list` | List all models with metadata, the Model ID a client sends for each, an image model's family and the components it still needs in the `Draws` column; while paired, end with one line on the paired machine (`--remote` lists its models, and which of them read images) |
| `model inspect <id\|name>` | Show full details for a model (arch, quant, capabilities, inference defaults, GGUF metadata, an image model's family and components), and the port it is being served on when it is; `--remote` reads the paired machine's |
| `model explain <id\|name> [--profile <name>]` | Show the launch gglib would make for the model, each argument with whose choice it was and why, the context fit, and every resolved inference parameter with the layer that supplied it |
| `model load <id\|name> [--context-size <N\|max>] [--pin]` | Load a model into memory on the daemon, as the app's Load does; `--pin` pins the endpoint to it first |
| `model unload <id\|name>` | Unload a model from memory on the daemon, as the app's Unload does |
| `model remove <id\|name>` | Remove a model from the library; refused while the model is being served under this data root (`--yes` skips the confirmation only) |
| `model update <id\|name> [flags]` | Change a model's stored metadata (name, parameter count, architecture, quantization, context length, metadata keys), its inference defaults (`--unset <param>` clears one), its own launch defaults (`--jinja auto|on|off`, `--mtp auto|on|off`), its projector (`--projector`, `--no-projector`) and an image model's components (`--component`, `--no-component`) |
| `model retag [<id\|name>] [--all] [--full]` | Re-derive auto-tags from the stored GGUF metadata; additive unless `--full` |
| `model capabilities <id\|name> [--set FLAG] [--unset FLAG]` | Show a model's capability flags, or override them |
| `model download <repo>` | Download a model from `HuggingFace`; an image model's companions come too, named with their sizes before it is queued |
| `model search <query>` | Search `HuggingFace` Hub for models; `--images` for image models |
| `model browse [category] [--size S] [--images]` | Browse popular GGUF models on the `HuggingFace` Hub |
| `model check-updates <id\|name>`, `model check-updates --all` | Check whether downloaded models have a newer commit on the Hub |
| `model upgrade <id\|name> [--yes]` | Download a model's latest version and update its row |
| `model verify <id\|name>` | Verify model integrity via SHA256 hash comparison |
| `model repair <id\|name>` | Re-download corrupt shards for a model |
| `serve <id\|name>` | Start llama-server for a model (respects per-model `server_defaults` from DB, overridable with `--context-size`); for an image model, pin the proxy to it and load it once through stable-diffusion.cpp's `sd-server`, refusing the chat-only flags (`--context-size`, `--mlock`, `--jinja`, MTP, sampling, a profile) by name |
| `chat <id\|name>` | Chat with a model interactively: the daemon runs each turn, through the endpoint, as it runs the chat page's, and the flags named are saved with the chat |
| `chat --continue <N>` | Resume a previous conversation by ID, on the machine it ran on; refused while the daemon is still replying to it, for the web page or a paired device |
| `chat … --thinking on\|off` | Switch the chat's Thinking on or off, as the chat page's switch does: the choice runs the session and the chat remembers it, on a new chat or with `--continue` |
| `chat <id\|name>`, files | Reads files in the directory it was launched in, read-only, never home or a system folder (`/`, `/usr`, `C:\Windows\System32`, ...), and says which on one `Files:` stderr line; under `--tools`, name `read_file` to keep the file tools |
| `q <text>` | Ask a question, with optional piped or file context; its file tools read the directory it was asked in by `chat`'s rule, and a question that reads none says why on one `Files:` stderr line; `--no-tools` for none |
| `q --image <path> <text>`, `chat <id\|name> --image <path>` | Attach a PNG or JPEG to the turn (repeatable); see [Images](#images) |
| `chat history` | List past conversations with message counts, and the chat each branch was made from |
| `chat export <id> [path] [--force]` | Write a conversation to the JSON file the chat page's Export saves, each image's bytes in it as a `data:` URL; `./conversation-<id>.json` without a path, that name inside a directory; an existing file is replaced only with `--force` |
| `draw "<prompt>" [--size WxH] [--count N] [--seed S] [-m MODEL] [-o PATH] [--remote]` | Draw with this machine's image model through the daemon, or with `--remote` with the paired machine's (`-m` then names one of its models, and without it that machine's default draws); one live line (queued, loading, sampling step/total, decoding), each PNG saved to `PATH` or `gglib-<unix>.png`, `-1`, `-2`, … for more than one, and `[image WxH] <path>` printed for each |
| `attachment save <id> [path] [--force]` | Write a stored image, such as one a tool made, to a file; `<id>` is the whole id or at least the 8 characters a chat's marker shows; an existing file is replaced only with `--force` |
| `run start -m <model> <prompt> [--follow]` | Start a reply the daemon finishes and print its id, or the reply as it arrives with `--follow` |
| `run list` | List the daemon's runs, newest first |
| `run show <id> [--follow]` | Print a run's reply so far; `--follow` keeps printing until it ends |
| `run cancel <id>` | Stop a run |
| `benchmark compare` | Run one prompt through several models and compare the outputs side by side |
| `benchmark perf` | Measure prompt-processing and token-generation throughput with llama-bench |
| `benchmark list`, `benchmark show <run-id>`, `benchmark model <model-id>` | List past runs, show one, or show one model's history (compare and perf) |
| `benchmark tune` | Sweep sampling parameters for one model against an agentic tool-calling task suite |
| `benchmark agentic` | Run the agentic task suite twice against one model, bypassing the gglib pipeline and through it, and report the difference |
| `gui` | Launch the Tauri desktop app |
| `web [--no-open]` | Make sure the daemon is running, print the web dashboard's link and open it in the browser (`--no-open` only prints) |
| `daemon run [--allowed-host HOST]` | Run the daemon, the one process that owns llama-server, in the foreground, on this machine only |
| `daemon status` | Show whether the daemon is running, and what it is doing |
| `daemon stop [-y]` | Stop the daemon and every server it owns; with `--remote`, the paired machine's, which asks first unless `-y` |
| `remote enable [--invite] [--relay URL] [--no-discovery] [--no-qr]` | Turn remote access on; it stays on across restarts until `disable`, and `--invite` also pairs a device |
| `remote disable` | Stop answering; with no daemon running, switch remote access off in settings |
| `remote status` | Show the tunnel's state, its peers, and what came through it |
| `remote invite [--no-qr]` | Pair one more device: mint its key and show a six-digit code that hands it over once |
| `remote list` | List the devices this machine has issued a key to |
| `remote forget <device>` | Retire one device's key and drop the runs it started; the others are untouched |
| `remote join [<ticket>-<code>\|<ticket>] [--port PORT]` | Bind a local port that is another machine's proxy; the first time redeems the invite's code for this device's own key, later a bare ticket or nothing reuses the pairing |
| `remote disconnect` | Close the local port; the far machine and the stored pairing stay |
| `mcp list` | List the configured MCP servers, with each one's status and tool count in the daemon when one is running |
| `mcp add --name <name> --command <cmd> [flags]` | Add an MCP server (a process gglib starts), with its arguments, working directory, `PATH` entries, environment and lifecycle (`eager` or `lazy`) |
| `mcp remove <server>` | Remove a server |
| `mcp enable <server>`, `mcp disable <server>` | Include a server's tools in chat, or leave them out |
| `mcp allow-remote <server>…`, `mcp deny-remote <server>…` | Offer servers' tools to paired devices' runs, or stop offering them |
| `mcp tools <server>` | List the tools the daemon's copy of a server offers its chats, starting it there if it is not running |
| `mcp test <server>` | Start a server for the test, list its tools, and stop it |
| `/retry`, `/edit <text>`, `/branch`, `/branches` (in a chat) | Answer the last question again, ask it again as `<text>`, copy the chat into a new branch, or list the chat's branches; see [Branches](#branches) |
| `proxy` | Start the OpenAI-compatible proxy (context comes from settings `default_context_size`, or is sized per launch when unset) |
| `proxy dashboard [--host HOST] [--port PORT]` | Live terminal view of a running proxy's active connections, slot context usage, prompt-cache health and reuse, and request history |
| `proxy trips [--since DAYS]` | The loop guard's log from this machine's database, daemon or not: requests scanned per UTC day, model and version, and the ones it noted or ended |
| `proxy test [<id\|name>]` | Send one real request through the running endpoint and say who answered and in how long, then how a client connects to it: the address, the key rule, the Model ID and a recipe per client, all the daemon's; with no model named, the pinned model, else the one loaded model |
| `proxy stop` | Stop the proxy on the running daemon; it keeps running there after `gglib proxy` or `gglib serve` detach |
| `config show` | Show every setting and the models directory; a stored secret is shown as `(set, not shown)` with the command that prints it |
| `config set <key> <value>` | Set one setting by the key `show` prints; `config set --help` lists the keys and what each takes. `default-model-id` takes a model's id or name, and `models-dir` stores the download folder, creating it |
| `config unset <key>` | Clear one setting, returning it to unset (for `default-context-size`, sized per launch again; for `models-dir`, the default folder) |
| `config reset` | Reset every preference to its default; keeps the joined machine, the devices it admits, remote access and the proxy's API key |
| `config reveal <key>` | Print a stored secret, `proxy-api-key` or `remote-pairing.api-key`, alone on stdout, so `$(gglib config reveal proxy-api-key)` is exactly the key |
| `config paths` | Show the resolved path of every gglib directory, then every `gglib` on `PATH` (which one `gglib` runs, which is running) and the desktop app, each with its version |
| `config profile list` | List named sampling profiles |
| `config profile show <name>` | Show one profile's parameters |
| `config profile set <name> [flags]` | Create or update a profile (only the flags passed are set; `--unset <param>` clears one) |
| `config profile remove <name>` | Delete a profile |
| `config profile install-templates` | Install the starter profiles: three sampling (coding, chat, creative) and six reasoning rungs (minimal…max) |
| `config llama install [--build] [--force]` (also `update`) | Install the pinned llama.cpp release when it is missing or older than the pin, or build it from source with `--build` |
| `config llama status` | Show what is installed, and where it stands against the pinned release |
| `config llama uninstall [--yes]` | Remove the llama.cpp installation |
| `config llama detect [--json]` | Detect GPU acceleration and check build readiness |
| `config sd install [--build] [--force]` (also `update`) | Install stable-diffusion.cpp's pinned `sd-server`, which serves image models, when it is missing or older than the pin: the pre-built release for this platform (a CPU-only build is warned about before it starts), or a source build with `--build`, where no release fits, or over a source build of a release |
| `config sd status` | Show whether `sd-server` is installed, as a download or a source build, with its release, platform, commit and path, and where it stands against the pinned release |
| `config sd uninstall [--yes]` | Remove what the image runtime's install put in `.sd/`, and say what was removed; refused while the daemon runs an image model |
| `config check-deps` | Check the system dependencies gglib needs to build, with install commands for any missing |
| `config fast-downloads [status\|enable\|disable\|prompt]` | Show, build or remove the optional `hf_xet` download accelerator's environment, or offer to build it |
| `completions <shell>` | Print a shell completion script to stdout |

### Shell Completions

Enable tab completion for your shell by piping the generated script into place:

| Shell | One-time setup |
|-------|----------------|
| fish | `gglib completions fish > ~/.config/fish/completions/gglib.fish` |
| bash | `gglib completions bash > ~/.bash_completion` |
| zsh | `gglib completions zsh > ~/.zsh/_gglib` |
| elvish | `gglib completions elvish > ~/.config/elvish/lib/gglib.elv` |
| powershell | `gglib completions powershell >> $PROFILE` |

Supported shells: `bash`, `zsh`, `fish`, `elvish`, `powershell`.

### Proxy Dashboard

`gglib proxy dashboard` connects to an already-running proxy's `GET /v1/gglib/proxy/status/stream` SSE endpoint (see [`gglib-proxy`'s Proxy Dashboard docs](../gglib-proxy/README.md#proxy-dashboard) for the full `DashboardSnapshot` data contract) and redraws a live terminal view in place on every update — active connections (model, phase, prompt progress), per-slot context-usage gauges, prompt-cache health and measured reuse, and total request counts.

The prompt-cache section shows any warnings the proxy raised (a cramped RAM budget, or a disk layer disabled because the model's attention keeps only part of the token history) followed by measured reuse: prompt tokens served from cache versus processed, in total and for the most recent request. These are raw counts from the upstream's own `usage` reporting — there is no estimated "time saved", since reuse is measured exactly but what it saved depends on a prefill that never ran.

```bash
# In one terminal
gglib proxy

# In another
gglib proxy dashboard
gglib proxy dashboard --host 127.0.0.1 --port 8123
```

This is a simple redraw-in-place view (via `crossterm` cursor moves), not a full raw-mode TUI — consistent with this crate's existing terminal-handling conventions (see `handlers/model/download/interactive.rs`). Falls back to plain sequential prints on a non-TTY stdout. Press `Ctrl+C` to exit.

### Proxy Cache Management

| Command | Description |
|---|---|
| `gglib proxy --cache --slot-dir <path>` | Start proxy with KV cache session persistence enabled |
| `gglib proxy cache-clear` | Clear KV cache for a session or all sessions on an already-running proxy |

Proxy cache-clear options:
| Flag | Description |
|---|---|
| `--host` | Proxy host (default: 127.0.0.1) |
| `-p`, `--port` | Proxy port (default: the stored `proxy_port` setting) |
| `--session-id` | Optional session ID to target (without it, clears all sessions) |
| `--api-key` | The proxy's API key, if it requires one (default: the stored `proxy_api_key` setting; also `GGLIB_API_KEY`) |

Cache flags (`gglib proxy`, `gglib serve`):
| Flag | Description |
|---|---|
| `--cache` | Persist llama-server slot state to disk per session |
| `--slot-dir <path>` | Where those slot files live (defaults to `<app-data-dir>/slots`) |
| `--cache-disk-gb <gb>` | Byte budget for on-disk slot cache eviction. Omit to auto-size from free disk space; also settable via `GGLIB_CACHE_DISK_GB`. Ignored for sliding-window/hybrid/recurrent models, where the disk layer is disabled automatically — `GGLIB_FORCE_HYBRID_DISK_CACHE=1` re-enables it. |

The host-RAM prompt cache and KV element types are **not** per-run flags. The
daemon builds its `ProcessManager` once at startup, so there is nothing for a
per-invocation value to attach to; both are auto-sized per launch, and the
environment switches (`GGLIB_DISABLE_CACHE_AUTOSIZE`, `GGLIB_DISABLE_KV_QUANT`,
`GGLIB_DISABLE_CACHE_REUSE`) are read by the daemon process. See
[KV cache tiering](../../docs/cache.md).

### Question Command

The `q` command supports piped input or file context:

```bash
# Simple question (uses the default model, or the library's only chat model)
gglib q "What is the capital of France?"

# Read context from a file
gglib q --file README.md "Summarize this project"

# Pipe context into the question
cat README.md | gglib q "Summarize this file"

# Use {} placeholder for inline substitution
echo "Paris, London, Tokyo" | gglib q "List these cities: {}"

# Pipe command output
git diff | gglib q "Explain these changes"

# Attach an image (PNG or JPEG); repeat --image for more than one
gglib q --image shot.png "What is the error on this screen?"
gglib q --image before.png --image after.png "What changed?"

# Debug: see the constructed prompt (-v is the global debug-logging flag)
gglib q --show-prompt --file CODE.rs "Explain this"

# Cleaner output for scripting (no prompt echo, no timings)
gglib q --quiet "What is 2+2?"

# Agentic mode: multi-step exploration with filesystem tools
gglib q "How is error handling structured in this project?"

# Agentic mode with piped context
git diff | gglib q "Review these changes for potential issues"
```

### Images

`--image <PATH>` attaches a PNG or JPEG to a turn, on `gglib q` and on
`gglib chat` (where it goes with the first message). It is long-form only and
repeatable; the images are sent in the order given. Inside a chat,
`/image <path>` attaches a file to the next message; the path is the rest of
the line, as typed (a `~` is not expanded).

```bash
gglib q --image shot.png "What is the error on this screen?"
gglib chat qwen3.8 --image diagram.png
gglib q --remote --image shot.png "What is the error?"   # the paired machine's model

# In the chat REPL
You: /image shots/error.png
  image error.png: 2560x1440, ~3600 tokens
You: what does the stack trace say?
```

`/draw` is the chat's Draw button: the model draws a picture for the next
message typed, and only that one. It writes the detailed prompt itself, draws
through the daemon's image model, and says what it drew; the line shows the
render's progress. The reply to that message must start with the call for
the picture: a model that answers in words instead, or calls only some other
tool, ends the turn with "the model did not ask for the picture; try again
or pick a model that calls tools". The picture is asked for once: after the
tool has run the model is offered no tools and can only answer in words,
and if it says nothing the answer is "The model said nothing after the
drawing tool ran." For that closing reply the model is told, in an
instruction that is not saved to the chat and not sent with later messages,
to say in a sentence or two what it asked the tool to draw, or what went
wrong when the tool drew nothing. The daemon's run draws: the turn says
`draw`, and the image model chosen as `image_model`. `/draw` says why when
nothing can draw (no image runtime or model, or a `--remote` session, whose
model is on the other machine).

```bash
You: /draw a red fox in the snow at dawn
```

`/draw` on its own arms the next message instead, and the description goes
on the line after it.

With more than one image model on the daemon, `/draw list` prints them,
`/draw with <model>` chooses one for the session by name or id and arms the
next message, and `/draw default` goes back to the daemon's default. The choice
lasts until the session ends, said on each turn that draws, and is not saved
with the chat; a chosen model
that can no longer draw is refused with the reason, never swapped for the
default.

```bash
You: /draw list
     7  qwen-image-q8  (Qwen-Image 2.1)
*    3  flux1-schnell  (Flux.1, default, loaded)
  /draw with <name or id> chooses one for this session; /draw default forgets it
You: /draw with qwen
the next message draws, with qwen-image-q8, this session's image model
```

- **Stored once, sent by id.** Each file is stored in this machine's database
  exactly as it is on disk, under the SHA-256 of its bytes, and the message
  names it by that id. The bytes become an `image_url` only in the request to
  the model. The CLI does not resize: a file is at most 8 MiB, and the images
  of one request at most 16 MiB together.
- **The receipt.** One stderr line per image says its name, its size in pixels
  and the prompt tokens it is estimated to cost. `gglib q --quiet` suppresses it.
- **A file that cannot be attached** — missing, not a PNG or a JPEG by its
  first bytes, or over the cap — is an error naming the path, before any model
  is looked up or loaded. `gglib q` still requires a question.
- **A model that cannot see** is refused by the daemon, by name, when the
  turn that carries the image is sent and before anything is loaded: a model
  of this machine needs a projector linked
  (`gglib model update <model> --projector <path>`). The whole chat counts, so
  a turn on a chat that holds an image is refused on a model without one too.
  With `--remote`, the paired machine's proxy answers.
- **On resume**, `gglib chat --continue <N>` shows an image of the last turn as
  a marker, `[image 2560x1440 3f9a2c1e]`, after its text: its size and the
  start of its id. The images the last turn's tools made are on a line of their
  own, and a tool's line in a live turn ends with the same markers.
- **Saving one.** `gglib attachment save 3f9a2c1e` writes that image to
  `./3f9a2c1e.png` (or `.jpg`); a path names the file or the directory. The
  start of an id that two images share is refused, as is one no image has, and
  an existing file is replaced only with `--force`.

### Branches

A saved reply is never rewritten (ADR 0017). Inside a chat, a change that
would discard or alter one is made on a new branch of the chat: a copy as far
as the change, which the session goes on in. The chat it was made on is kept
as it was, and the web page and ggchat show both.

- `/retry` answers the last question again. A reply already saved stays where
  it is, and the new one is written on a branch; a question nothing answers
  yet is answered where it is.
- `/edit <text>` asks the last question again as `<text>`, with the images it
  carried. While nothing answers it, it is changed in place; otherwise the
  edit goes on a branch, and the reply with it.
- `/branch` copies the whole chat into a new branch to go on in.
- `/branches` lists the points where the chat's branches part, each branch by
  its chat's id and its line, this chat's marked. `gglib chat --continue <ID>`
  opens one, and `gglib chat history` names the chat each branch was made from.

```text
You: /retry
Saved as a new branch, chat #14. Chat #12 is kept as it was.
...
You: /branches
Branches along chat #14:
  At the reply #31:
    #12     Day 1: temples
  * #14     Day 1: gardens and tea houses
Open one with: gglib chat --continue <ID>
```

### Rendering Modes

The CLI auto-detects its output target and selects a rendering mode:

| Stdout target | `--quiet` | Mode     | Behaviour |
|---------------|-----------|----------|-----------|
| TTY           | no        | **Rich** | Buffers tokens → renders Markdown via [termimad](https://crates.io/crates/termimad) |
| TTY           | yes       | **Raw**  | Streams tokens directly, suppresses stderr |
| Pipe / file   | either    | **Raw**  | Streams tokens directly (no ANSI escapes) |

In **Rich** mode a spinner runs on stderr while the response is being received,
so the terminal never appears frozen. Once the full response arrives it is
rendered in one pass with a custom Markdown skin that can be read on a light
terminal and on a dark one:

- **Headings** — bold, in the terminal palette's cyan
- **Inline code** — the palette's cyan, with no background
- **Code blocks** — the palette's green, with no background, indented 2 columns
- **Body text**, bold and italic included — the terminal's own text colour

The skin is built by `presentation::style::get_markdown_skin()` and uses
`term_text()` for terminal-width-aware line wrapping.

In **Raw** mode each token is printed to stdout as it arrives — identical to the
pre-Rich behaviour. This keeps piped output clean and machine-parseable:

```bash
# Pipe-safe: only the raw answer reaches the file
gglib q "Summarize this" > answer.txt

# Quiet mode: suppresses tool progress, reasoning, iteration counts
gglib q --quiet "What is 2+2?" | pbcopy
```

### Thinking Block

When a reasoning model emits chain-of-thought tokens (via `ReasoningDelta`
events), the CLI wraps them in a visually distinct
block on stderr:

```text
  ╭─ 💭 Thinking ───────────────────────────╮
  (dim) The user is asking about … (dim)
```

The thinking block uses a **top border only** — no side or bottom borders.
This is deliberate: SSE chunks arrive at arbitrary byte boundaries, so
line-prefixing would cause visual corruption. Instead the body is rendered
in `DIM` mode (`\x1b[2m`) and reset (`\x1b[0m`) when the thinking phase
ends.

Thinking visuals are suppressed when `--quiet` is set or stderr is not a TTY.

### Inline Thinking Reclassification

Reasoning content is split from response text upstream by llama-server's
`--reasoning-format auto`. The CLI consumes pre-classified
`AgentEvent::ReasoningDelta` and routes reasoning to stderr while answer
text reaches stdout. This works regardless of rendering mode.

**Set a default model** to avoid using `--model` every time. With no
default, `gglib q` asks the library's only chat model when it holds exactly
one, and says which:

```bash
gglib config set default-model-id 1
```

## Usage

```bash
# Add a local model
gglib model add ~/models/llama-2-7b.Q4_K_M.gguf

# Re-import one already in the library, refreshing its derived metadata
# (capabilities, quantization, context length, expert counts, tags, spec)
gglib model add --reimport ~/models/llama-2-7b.Q4_K_M.gguf

# List all models
gglib model list

# Give a model image input by linking it to a projector (an mmproj GGUF),
# and take it away again. A download from a repository that has projectors
# fetches one and links it; `model download <repo> --list-quants` shows which.
gglib model update 1 --projector ~/models/mmproj-F16.gguf
gglib model update 1 --no-projector

# Link an image model's components (vae, clip_l, t5xxl, llm), and unlink one.
# A download of an image model fetches and links them itself.
gglib model update 2 --component vae="$HOME/models/ae.safetensors" --component t5xxl="$HOME/models/t5xxl_fp16.safetensors"
gglib model update 2 --no-component t5xxl

# Pin one model to an OpenAI-compatible endpoint (proxy stack, dashboard included)
gglib serve 1 --port 8123

# Same, with KV cache session persistence on disk
gglib serve 1 --cache --slot-dir ~/.gglib/slots

# By name, with a default inference profile for bare-model requests
gglib serve qwen3.6 --profile chat

# Search HuggingFace
gglib model search "llama 3 GGUF"

# Search for image models
gglib model search flux --images

# Download from HuggingFace
gglib model download TheBloke/Llama-2-7B-GGUF --quantization Q4_K_M

# Download an Unsloth Dynamic ("UD-") quant -- distinct from the plain quant
# of the same suffix, e.g. "UD-Q6_K" vs "Q6_K"
gglib model download unsloth/Qwen3-Coder-Next-GGUF --quantization UD-Q6_K
```

## Design Decisions

1. **Composition Root** — `bootstrap.rs` wires all dependencies (DI without framework)
2. **Clap Derive** — Uses clap's derive macros for type-safe argument parsing
3. **Handler Pattern** — Each command has a dedicated handler for testability
4. **No Event Emitter** — Download progress is read as queue snapshots and drawn on stderr by the download board (`handlers/model/download/board.rs`) through `CliConsole`, with no broadcast bus

<!-- module-docs:end -->
