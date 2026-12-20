# gglib model

The library. A model is a GGUF file gglib has read: its architecture,
quantization, trained context, whether it sees images, and tags for whether
it reasons and calls tools. Every other command
names a model by the id or name shown here.

<!-- snippet: model-list -->
```console
$ gglib model list
Found 3 model(s):

ID  Name                      Model ID               Params   Arch         Quant    Size       Context    Images  Draws Added                File Path
------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
3   Qwen3.8-27B               Qwen3.8-27B            27.3B    qwen35       UD-Q8_…  30.16 GiB  262144     yes     --    2026-12-13 10:31:05  /Users/mmogr/.local/share/llama_models/unsloth_Qwen3.8-27B-GGUF/Qwen3.8-27B-UD-Q8_K_XL.gguf
2   Gemma-4-26B-A4B-It        Gemma-4-26B-A4B-It     25.2B    gemma4       UD-Q8_…  27.87 GiB  262144     yes     --    2026-12-13 10:30:51  /Users/mmogr/.local/share/llama_models/unsloth_gemma-4-26B-A4B-it-GGUF/gemma-4-26B-A4B-it-UD-Q8_K_XL.gguf
1   Qwen3-4B-Instruct-2507    Qwen3-4B-Instruct-2507 4.0B     qwen3        Q8_0     3.99 GiB   262144     --      --    2026-12-13 10:30:31  /Users/mmogr/.local/share/llama_models/unsloth_Qwen3-4B-Instruct-2507-GGUF/Qwen3-4B-Instruct-2507-Q8_0.gguf
```
<!-- /snippet -->

While this machine is paired, `list` ends with one line on the paired
machine, connected, away or not, without asking that machine anything;
`list --remote` lists that machine's models by their ids there, and
`inspect --remote` reads one of them.

## `add`, `list`, `remove`, `update`

The library itself. `add <file>` reads a GGUF where it lies and registers
it; nothing is copied. `list` sorts by added, name, params, or benchmark
speed.

- `add` asks for the parameter count, offering the one the file gives;
  `--param-count <billions>` answers it ahead of time. With no terminal to
  ask (a script, SSH) it takes the file's count and says so, or refuses and
  names `--param-count` when the file gives none.
- `remove` drops a model's row and leaves its file. It refuses a model that
  is being served under the same data root, and says how to stop it;
  `-y` / `--yes` skips the confirmation and stops nothing, and with no
  terminal to ask it is needed.
- `update` changes a model's metadata, including the companion files of an
  image model (below), and the model's own launch defaults: `--jinja
  auto|on|off` for chat templates and `--mtp auto|on|off` for speculative
  decoding, each below what a launch itself asks for and above the model's
  tags. [`explain`](#explain) shows the flag each one puts on the command
  line, and that it was yours.

## `inspect`

Everything gglib read from one file, and what it derived: tags, capability
flags, and whether the model is being served, on which port.

<!-- snippet: model-inspect -->
```console
$ gglib model inspect Qwen3-4B-Instruct-2507
------------------------------------------------------------
  Model: Qwen3-4B-Instruct-2507
------------------------------------------------------------
  ID             : 1
  File           : /Users/mmogr/.local/share/llama_models/unsloth_Qwen3-4B-Instruct-2507-GGUF/Qwen3-4B-Instruct-2507-Q8_0.gguf
  Projector      : none (text only)
  Parameters     : 4.0B
  Architecture   : qwen3
  Quantization   : Q8_0
  Context Length : 262144 tokens
  Serving        : yes (port 9300)

  Tags
------------------------------------------------------------
  reasoning, agent

  Capabilities
------------------------------------------------------------
  supports-system-role  : yes
  requires-strict-turns : no
  supports-tool-calls   : yes
  supports-reasoning    : yes

  Timestamps
------------------------------------------------------------
  Added          : 2026-12-13 10:30:31 (1 min ago)
------------------------------------------------------------
```
<!-- /snippet -->

- `--metadata` adds the raw GGUF key-value metadata; `--json` prints the
  whole record for a script.
- `inspect` names an image model's family and each component, linked or
  missing.

## `explain`

The launch gglib would make for the model, without making it: the command
it would run, written for the shell of the machine that runs it (a POSIX
shell on Linux and macOS, PowerShell on Windows, a value quoted where that
shell would read it otherwise), which starts the same server when pasted
there. It names the engine by its path in gglib's data folder, which is on
no PATH, and the port as `0`, which the engine reads as any free port (a
load takes the next free one above the base); when the engine is not
installed, the line says so and how to install it instead. Then each
argument beside whose choice it was (the model author's,
gglib's, or yours) and why, then the context size the model would be served
at and how it was fitted, under the sentence the app shows below the
model's name ("Fits this machine with 128K context, of 256K trained.")
and, when the budget, the weights and the KV cost are known, what that
context needs of the share of the memory budget gglib spends. When a loaded model would have to go first, one
more line says which and why: it would not fit beside it, the second slot is
taken, or one image model is loaded at a time.
Then every resolved sampling parameter, beside the layer that supplied it.
All of it comes from the same code a launch runs, so, but for the port, it
cannot describe a launch or a hierarchy different from the one that happens, and
`GET /api/models/{id}/explain` answers with the same thing.

<!-- snippet: model-explain -->
```console
$ gglib model explain Qwen3-4B-Instruct-2507

  Launch for Qwen3-4B-Instruct-2507 (id 1)
  '/Users/mmogr/Library/Application Support/gglib/.llama/bin/llama-server' -m /Users/mmogr/.local/share/llama_models/unsloth_Qwen3-4B-Instruct-2507-GGUF/Qwen3-4B-Instruct-2507-Q8_0.gguf --host 127.0.0.1 --port 0 --metrics --parallel 1 -c 131072 --jinja --reasoning-format deepseek --cache-ram 100813 --cache-type-k q8_0 --cache-type-v q8_0

  -m                  /Users/mmogr/.local/share/llama_models/unsloth_Qwen3-4B-Instruct-2507-GGUF/Qwen3-4B-Instruct-2507-Q8_0.gguf ← model author: the weights, as published
  --host              127.0.0.1    ← gglib: loopback only; the endpoint is the address you share
  --port              0            ← gglib: any free port; a load takes the next free one above the base, and the endpoint's port does not move
  --metrics                        ← gglib: the dashboard reads them
  --parallel          1            ← gglib: one request at a time per model, so each gets the whole context; the queue holds the rest
  -c                  131072       ← gglib: the largest rung that fits beside the weights on this machine
  --jinja                          ← gglib: tagged agent: tool calls need the model's own template
  --reasoning-format  deepseek     ← gglib: tagged reasoning: thinking is split from the answer
  --cache-ram         100813       ← gglib: sized when loaded: free RAM after the weights, the KV cache and the other loaded models
  --cache-type-k      q8_0         ← gglib: q8_0 halves the KV cache at no measured cost
  --cache-type-v      q8_0         ← gglib: q8_0 halves the KV cache at no measured cost

Context
  Fits this machine with 128K context, of 256K trained.
  serves at              131072 (fitted to hardware)
  fitted to hardware     131072
    memory               fits (13.55 GiB of 86.40 GiB usable)
    device budget        96.00 GiB
    weights              3.99 GiB
    kv bytes/token       78336
    kv cache             9.56 GiB
    trained window       262144
    before snapping      262144

  Sampling for Qwen3-4B-Instruct-2507 (id 1)
-------------------------------------------------------------------------------------
  temperature             1.0     ← per-model defaults (auto-detected: reasoning tag)
  top_p                   0.95    ← per-model defaults (auto-detected: reasoning tag)
  top_k                   20      ← per-model defaults (auto-detected: reasoning tag)
  presence_penalty        1.5     ← per-model defaults (auto-detected: reasoning tag)
  repeat_penalty          1.0     ← per-model defaults (auto-detected: reasoning tag)
  min_p                   0.0     ← per-model defaults (auto-detected: reasoning tag)
  frequency_penalty       —       ← unset by design
  dynatemp_range          —       ← unset by design
  dynatemp_exponent       —       ← unset by design
  top_n_sigma             —       ← unset by design
  dry_multiplier          —       ← unset by design
  dry_base                —       ← unset by design
  dry_allowed_length      —       ← unset by design
  dry_penalty_last_n      —       ← unset by design
  max_tokens              32768   ← per-model defaults (auto-detected: reasoning tag)
  reasoning_effort        —       ← unset by design
        · the template lists no level
  reasoning_budget_tokens —       ← unset by design
-------------------------------------------------------------------------------------
  Operator flags (gglib proxy --temperature, ...) outrank every layer above.
  Client sampling is ignored, except max_tokens, reasoning_budget_tokens.
```
<!-- /snippet -->

The layers, from strongest to weakest, are in
[Sampling resolution](../sampling.md).

## `load`, `unload`

The app's Load and Unload, from the terminal. `load` asks the daemon to
start the model's server, llama-server or sd-server for an image model,
and the daemon keeps it resident after the command returns; `list` then
shows it serving. A model already loaded is reused. `--context-size N` (`-c`) or
`--context-size max` sets the context it is served at; omitted, the daemon
fits one. `--pin` pins the endpoint to the model first, as `gglib serve`
does, so every request for another model is refused while the pin holds;
an endpoint already on otherwise is switched to the model only once you say
yes, or with `-y` ([Switching](proxy.md#switching)). A plain load turns the endpoint on
with the model; when another program holds the endpoint's port the model
loads all the same, and a second line says the endpoint is off and why, as
`gglib daemon status` does. A pinned load exists to serve the endpoint, so
there a taken port is the failure. `unload` asks the daemon to stop the model's
server; one that is not loaded is said so, in the daemon's words.

Illustrative, not a recording: the two lines are the daemon's sentences.

```console
$ gglib model load 3
  Server started on port 9301
$ gglib model unload 3
  Server for model 3 stopped
```

## `download`, `search`, `browse`

Hugging Face. `search <query>` and `browse` (popular repositories) find a
model; `download <repo>` fetches it, `-q <QUANT>` picks a quantization, and
`--list-quants` lists the ones a repository offers, each with whether it
fits this machine, judged as a download without `-q` picks one, and ★ on
the one it would take (where a quantized file's type lies past the part the
listing reads, it asks the download's own pick, which reads further and
takes a few seconds more).
The GUI's table shows the same listing.

<!-- snippet: model-search -->
```console
$ gglib model search "gemma 3 instruct" --limit 5
🔍 Searching HuggingFace Hub for 'gemma 3 instruct'...

📋 Found 5 models:
────────────────────────────────────────────────────────────────────────────────
 1. DavidAU/gemma-4-31B-it-Mystery-Fine-Tune-HERETIC-UNCENSORED-Thinking-Instruct-GGUF (↓12.3K ❤65)
    Quantizations: INSTRUCT-Q4_K_S, INSTRUCT-Q6_K, Thinking-Q4_K_S, Thinking-Q6_K

 2. mradermacher/gemma-3-12b-it-vl-Polaris-GLM-4.7-Flash-VAR-Thinking-Instruct-Heretic-Uncensored-i1-GGUF (↓11.4K ❤6)
    Quantizations: IQ1_M, IQ1_S, IQ2_M, IQ2_S, IQ2_XS, IQ2_XXS, IQ3_M, IQ3_S, IQ3_XS, IQ3_XXS, IQ4_NL, IQ4_XS, Q2_K, Q2_K_S, Q3_K_L, Q3_K_M, Q3_K_S, Q4_0, Q4_1, Q4_K_M, Q4_K_S, Q5_K_M, Q5_K_S, Q6_K

 3. mradermacher/gemma2-9b-cpt-sea-lionv3-instruct-i1-GGUF (↓4.1K ❤1)
    Quantizations: IQ1_M, IQ1_S, IQ2_M, IQ2_S, IQ2_XS, IQ2_XXS, IQ3_M, IQ3_S, IQ3_XS, IQ3_XXS, IQ4_NL, IQ4_XS, Q2_K, Q2_K_S, Q3_K_L, Q3_K_M, Q3_K_S, Q4_0, Q4_1, Q4_K_M, Q4_K_S, Q5_K_M, Q5_K_S, Q6_K

 4. mradermacher/gemma-3-12b-it-vl-GLM-4.7-Flash-INSTRUCT-Thinking-Hybrid-Heretic-Uncensored-i1-GGUF (↓3.1K ❤3)
    Quantizations: IQ1_M, IQ1_S, IQ2_M, IQ2_S, IQ2_XS, IQ2_XXS, IQ3_M, IQ3_S, IQ3_XS, IQ3_XXS, IQ4_NL, IQ4_XS, Q2_K, Q2_K_S, Q3_K_L, Q3_K_M, Q3_K_S, Q4_0, Q4_1, Q4_K_M, Q4_K_S, Q5_K_M, Q5_K_S, Q6_K

 5. lm-kit/gemma-3-1b-instruct-gguf (↓2.7K ❤3)
    Quantizations: F16, Q2_K, Q3_K_L, Q3_K_M, Q3_K_S, Q4_K_M, Q4_K_S, Q5_K_M, Q5_K_S, Q6_K, Q8_0

💡 To download a model: gglib model download <model_id>
💡 To list quantizations: gglib model download <model_id> --list-quants
```
<!-- /snippet -->

Downloads run on the daemon, through the queue the desktop app uses, so a
download started here shows there and the reverse. In a terminal the command
becomes a live monitor:

<p align="center">
  <img src="../assets/cli-model-download.gif" alt="gglib model download: the queue monitor, from the first bytes to the registered file" width="760">
</p>

- **[a]** queues another model while one is in flight; **[q]**, `Esc` or
  `Ctrl-C` drains the queue once, and a second press force-quits. The bar
  shows the phase: `Downloading` → `Registering` →
  `Completed`, `Failed` or `Cancelled`. Without a terminal the monitor is
  plain lines.
- Transfers are native HTTP, resumable and checksum-verified, with a large
  file fetched as several ranges at once, so downloads are fast with nothing
  to set up.
- A download that comes with a projector links it, so the model reads images
  from day one. An image model's `download` brings its family's companions
  too: before it queues, the command names them with their sizes, those
  already here and the bytes to fetch, and its last line says which were
  linked.
- `search --images` and `browse --images` look for image models.
- Private and gated repositories need `HF_TOKEN`, a token that may read them,
  in the environment: for the command that asks, and where gglib's service is
  started. A command and the daemon each read it once, as they start: `search`,
  `browse`, `check-updates`, `upgrade` and `download --list-quants` ask the
  Hub with the command's own, while a queued download, an `upgrade`'s among
  them, runs on the daemon and uses the daemon's, so the daemon must have been
  started with it.

The transfer engine is described in the
[download module](../../crates/gglib-cli/src/handlers/model/download/README.md).

## `check-updates`, `upgrade`

`check-updates <model>`, or `--all`, compares each file recorded for a
downloaded model with what its repository holds now, in one request to the
Hub, and prints the same line the app shows: `Up to date`, or how many files
changed, were added or are gone (`2 files changed, 1 added`), then each of
those files and the `upgrade` command. A commit that touches none of the
model's files, a README edit say, is no update. It reads no file on disk.

`upgrade <model>` brings a model's files to what its repository holds now: a
file that changed there, one that is damaged on disk and one that is missing
are put right alike. It makes the same check, and when files differ it lists
them and asks. The download is the daemon's, as `gglib model download`'s is:
it checks every file on disk, keeps each one that matches and fetches the
rest. It shows on the service, can be cancelled there, and Ctrl-C leaves it
running. On a model that is up to date nothing is asked, and when every file
on disk matches too, nothing is fetched.

- Nothing is replaced until every new file is in and checked. An upgrade that
  is cancelled or fails part-way leaves the model as it was, and the next one
  carries on from what was fetched.
- The new files are stored beside the old ones until then, so the disk needs
  room for both. Each file is fetched only when there is room for it and for
  the later ones sure to be fetched; an upgrade that runs out of room stops
  there, and the model is as it was.
- An old file the repository has no more is deleted once the new ones are in:
  only one that was downloaded as the model's weights or its projector, and
  that no model uses. A projector you linked by hand stays, and so do an
  image model's companions.
- A model whose file you pointed somewhere else stays there when its weights
  are beside that file as the repository has them, and nothing is fetched for
  them. Otherwise the whole model is brought to the models folder, and the
  finished line says where your file was left. Nothing in the folder you chose
  is replaced or deleted either way.
- An image model gets the companions its recipe draws with and it has none
  of, as a first download brings them.
- The model is found by its files. Another size added to the repository
  changes what gglib calls yours, and nothing else. A model whose file was
  renamed is found by its label, compared as it is, case ignored: a variant
  that only holds it as a token (`UD-Q4_K_M` for `Q4_K_M`) is not the model. A
  model the repository does not have at all is told so by both commands, and
  nothing is touched.
- `gglib model download` of a variant you already have is the same operation:
  the model keeps its row, its name, its tags and its settings.
- Like `remove`, `upgrade` refuses a model that is being served under the
  same data root, before it asks the Hub anything; `-y` skips the
  confirmation and stops nothing.
- `update --quantization` is refused for a model that came from the Hub:
  there its label names its variant.

## `verify`

`verify` computes SHA-256 over a model's files and compares them with what
was recorded.

It ends with one verdict, the one the app's inspector shows too:
`Unhealthy`, with how many files are damaged (`✗ Unhealthy · 2 files
damaged`), and exit status 1 when any file is corrupt or missing; else
`Healthy`, every file having matched the SHA-256 recorded for it. `gglib model
upgrade` puts a damaged file right.

## `retag`, `capabilities`

What gglib derived from the file, and how to change it.

- `retag` re-derives the auto-tags from persisted GGUF metadata. Run it
  when a release adds a tag, so the library gains it. It is additive by
  default and never touches
  user-curated tags; `--full` rebuilds the auto namespace only.
- `capabilities <model>` shows the capability flags (system role, strict
  turns, tool calls, reasoning); `--set` and `--unset`, repeatable,
  override them. When llama-server launches a model on this machine, its own
  answer becomes the tool flag until you set it; a model whose tool flag is
  off is sent no tools.

[Tags & capability detection](../tags.md) explains each tag and flag.

## Image models

An image model (Flux.1, SDXL, Qwen-Image 2.1, Z-Image, FLUX.3 Image Klein
or FLUX.2 klein, known from its tensor names) draws with companion files
beside its weights.

- A file's name picks its variant: with "turbo" in it, in any case, a
  Qwen-Image 2.1 file draws as Turbo (its 8-step sigma schedule, guidance
  1.0) and a Z-Image file as Z-Image Turbo (8 steps, guidance 1.0); without
  it, Qwen-Image 2.1 draws as base and Z-Image as base Z-Image (28 steps,
  guidance 5.0).
- FLUX.3 Image Klein draws at 16 steps, guidance 1.0, with the FLUX.2 VAE
  and Qwen3-VL 4B. A Klein file with "base" in its name, in any case, is
  Klein base, which is not drawn: a request for it is refused.
- FLUX.2 klein (the 4B model) draws at 4 steps, guidance 1.0, with the
  FLUX.2 VAE and Qwen3 4B. A FLUX.2 klein file with "base" in its name, in
  any case, is klein base, which is not drawn: a request for it is refused.
- `list` names a model's family in the `Draws` column, with the components
  it still needs; `inspect` names the family and each component, linked or
  missing.
- `add` and `update` link a component with `--component <role>=<path>`
  (`vae`, `clip_l`, `t5xxl` or `llm`, repeatable) and unlink one with
  `--no-component <role>`. A file is linked only when its tensors are that
  role's for the model's family.

Drawing is [`gglib draw`](draw.md).

## Flags

`gglib model <subcommand> --help` lists every flag.
