# The gglib command line

One page per command, each showing the command running. `gglib <command>
--help` lists every flag: clap generates it from the same source the binary
parses, so it cannot drift, and these pages do not repeat it beyond the
groups several commands share. They cover what `--help` cannot: what a
command is for, what it prints, which rules it follows, and how the commands
fit together.

Start at [`gglib up`](up.md). Everything else is here for when you want to
choose.

## Everything goes through the daemon

One process owns llama-server: the **gglib daemon**. It holds an exclusive
lock on the data directory, and every other surface, this command line, the
desktop app, the web page, a paired device, is a client of it. No command
spawns llama-server itself.

```text
  gglib up ─┐
  gglib q  ─┤                    ┌──────────────────┐
  gglib    ─┼──► gglib daemon ──►│   llama-server   │
  chat      │    (owns the       │  (1–2 resident)  │
  Desktop  ─┤     runtime,       └──────────────────┘
  app       │     holds the lock)          ▲
  Web page ─┘           │                  │
                        └── admission queue ┘
```

That is why a model started from the desktop app is the model the proxy
serves, why the endpoint keeps running after you close the terminal that
started it, and why a command that needs the runtime starts a daemon when
none is up. A *foreign* process on the daemon port is never fought: it is
reported as an error.

## Global options

| Option | Effect |
|---|---|
| `-v`, `--verbose` | Debug-level logging, and a log file under `logs/` |
| `-h`, `--help`; `-V`, `--version` | `--version` ends with the commit the binary was built from |

`--remote`, do this on the machine this one is paired with, is not one of
them: it goes after the command it is for, and only the commands that reach
the paired machine take it and show it in `--help` ([Remote
access](../remote.md#using-it)).

## The commands

Grouped as `gglib --help` groups them.

| | Command | For |
|---|---|---|
| **Getting started** | [`up`](up.md) | Nothing → a working endpoint, in one command |
| **Management** | [`model`](model.md) | The library: add, list, download, verify, upgrade, inspect, explain |
| | [`config`](config.md) | Settings, sampling profiles, the engines, dependencies, paths |
| | [`mcp`](mcp.md) | Tool servers for `chat`, `q` and the chat page |
| **Inference** | [`serve <model>`](proxy.md#serve) | The endpoint pinned to one model |
| | [`chat <model>`](chat.md#chat) | An interactive session with tools |
| | [`q`](chat.md#q) | One question, pipe-friendly |
| | [`chat export <id>`](chat.md#conversations-persist) | Write a conversation, its images in it, to the JSON file the chat page's Export saves |
| | [`run`](chat.md#run) | A reply the daemon finishes while you do something else |
| | [`draw`](draw.md) | Draw a picture with this machine's image model, or with `--remote` the paired machine's |
| | [`attachment save`](chat.md#attachment-save) | Write an image a chat stored to a file |
| **Interfaces** | [`gui`](proxy.md#gui-and-web) / [`web`](proxy.md#gui-and-web) | The desktop app and the web page |
| | [`proxy`](proxy.md) | The OpenAI-compatible endpoint, every model, swapped on demand |
| | [`daemon`](proxy.md#daemon) | Inspect or stop the process that owns the runtime |
| | [`remote`](../remote.md) | This machine's endpoint on your other machines and your phone |
| **Measurement** | [`benchmark`](benchmark.md) | Compare outputs, measure throughput, tune sampling, measure the pipeline |
| **Shell** | `completions <shell>` | A completion script for bash, zsh, fish, elvish or powershell |

## Flags several commands share

`proxy`, `serve`, `chat` and `q` are built from the same flag groups. Learn
them once; the last column says which commands take each.

| Group | Flags | What to know | On |
|---|---|---|---|
| **Context** | `--context-size` / `-c`, `--mlock` | `--mlock` locks the weights in memory. `--context-size` is a number, or `max` for the model's trained window. Left out, the first of these that is set wins: the model's own default, your global default, the size fitted to the model and this machine, then 4096. [`model explain`](model.md#explain) shows the result. `proxy` takes `--default-context-size` instead, for every model it serves. A chat's context is its model's own setting. | `serve` |
| **Sampling** | `--temperature`, `--top-p`, `--top-k`, `--min-p`, `--max-tokens`, the penalties, DRY, dynatemp, `--top-n-sigma`, `--reasoning-effort`, `--reasoning-budget-tokens` | One layer of a five-level hierarchy: request → profile → this model → your global default → the model's own recipe. [Sampling resolution](../sampling.md) has the rules; `model explain` shows which layer won. `chat` and `q` take only `--max-tokens`, which the chat keeps ([chat](chat.md#sampling)). | `proxy`, `serve`; `--max-tokens` on `chat`, `q` |
| **Profile** | `--profile <name>` | A named sampling profile ([config profile](config.md#profile)) for this run, where one model is named. | `serve`, `chat`, `q` |
| **Cache** | `--cache`, `--slot-dir`, `--cache-disk-gb` | The on-disk slot cache. KV quantization and the host-RAM prompt cache are sized by the daemon at every launch, not per run: [KV cache tiering](../cache.md). | `proxy`, `serve` |
| **Access** | `--host`, `--api-key`, `--allowed-host` | A loopback bind with no key given and none stored runs unauthenticated. Binding elsewhere mints a key and stores it, as `gglib remote enable` does among others, and a stored key is demanded on loopback too; `gglib config reveal proxy-api-key` prints it. Every host a client will reach the endpoint by is named with `--allowed-host` (the DNS-rebinding guard). | `proxy`, `serve` |
| **MTP** | `--mtp-draft-n-max`, `--mtp-draft-p-min` | Speculative decoding, on by itself for `mtp`-tagged models; `--mtp-draft-n-max 0` forces it off. | `serve` |
| **Tool limits** | `--tool-timeout-ms`, `--max-parallel-tools` | How long one tool call may take, and how many may run at once ([chat](chat.md#guardrails-for-tool-calls)). | `chat`, `q` |

`up` takes none of them: it is the defaults, on purpose.

### Short flags

Each letter means one flag wherever it is taken; every other flag is long
only.

| Short | Long | On |
|---|---|---|
| `-c` | `--context-size` | `serve`, `model load`, `benchmark` |
| `-f` | `--follow` | `run start`, `run show` |
| `-m` | `--model` | `q`, `draw`, `run start`, `benchmark` |
| `-n` | `--limit` | `chat history`, `benchmark list`, `model search`, `model browse` |
| `-o` | `--output` | `draw` |
| `-p` | `--port` | `up`, `serve`, `proxy` and its subcommands |
| `-q` | `--quantization` | `model download` |
| `-s` | `--system-prompt` | `chat`, `benchmark compare` |
| `-v` | `--verbose` | every command |
| `-y` | `--yes` | every command that asks |

### Questions

A question is asked only of a terminal. With none (a script, a pipe, SSH
without one) nothing is asked, the input is not read for an answer, and
nothing waits: a
command takes the answer it can state and says so, as `model add` takes
the parameter count the file gives, or it does nothing and names, in one
sentence, the flag that answers the question, usually `--yes`.

## How these pages were made

Every output block on these pages but two was recorded by running the command, with
[`docs/screenshots/snippets.py`](../screenshots/snippets.py), against a gglib
in a home folder of its own, with three models. A recording shows the gglib
of the day it was made, and stays as it is when gglib changes:

<!-- recorded -->
The blocks on these pages were recorded on 2026-12-13, with gglib 0.42.0-rc.1 (a1468c8fcabe).
<!-- /recorded -->

The checks of a release's pull request fail once the recordings are more
than 30 days old.

The machine's user is shown as `mmogr`, and the recording copy's ports as the
ports a default install has: the daemon on 9887, the endpoint on 8080 and
llama-server from 9300. The two exceptions, the `load`/`unload` block in
[model.md](model.md) and the question `serve` asks in [proxy.md](proxy.md),
are marked as illustrative where they stand.

## See also

- [The README](../../README.md): what gglib is, and how to point a client at it
- [Client configuration](../clients.md) · [Sampling](../sampling.md) ·
  [Tags](../tags.md) · [KV cache](../cache.md) · [Remote access](../remote.md)
- [gglib-cli](../../crates/gglib-cli/README.md): the Rust behind these commands
