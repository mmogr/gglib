# gglib chat, q and run

Three ways to ask a model from the terminal. `chat` is a session with tools
that remembers; `q` is one question, built for pipes; `run` starts a reply
the daemon finishes while you do something else. Every one goes through the
daemon, so the model it loads is the model the proxy and the chat page see.
`chat` and `q` are clients of the same door as the chat page: the daemon runs
each turn through the endpoint, with the chat's tools, and saves it to the
chat. While the model loads, the reply waits on one line on stderr,
`Loading Qwen3-4B… 12 s`.

<!-- snippet: q -->
```console
$ gglib q "Write a haiku about a cold start"
I'll create a haiku about a cold start. A haiku typically follows a 5-7-5 syllable 
structure and often captures a moment in nature or a simple observation.

Cold engine starts,  
Silent gears wait for breath—  
Winter's first step.

This haiku captures the quiet anticipation of a cold start, focusing on the stillness 
before movement and the initial, hesitant beginning of something new, much like winter's
first steps.
  4.3 s · 78 t/s · 3 tokens reused

Continue chatting? (Y/n): 
n
```
<!-- /snippet -->

## `q`

One-shot. `{}` in the question is replaced by piped or `--file` input, and
`--quiet` strips tool progress and reasoning tokens for a script.
Without `-m` it asks the default model (`default-model-id`, [config set](config.md#set-unset-show)).
With no default it asks the library's only chat model and says which on
stderr (`Model: <name> (the only chat model in the library)`, not under
`--quiet`); with no chat model, or several, it says to name one or set a
default. Under `--remote` it asks the model last asked of that machine.

<!-- snippet: q-pipe -->
```console
$ grep -E "WARN|ERROR" server.log | gglib q --quiet "What went wrong here?"
The log entries indicate a critical issue with the database connection pool in the application. Here's what went wrong:

1. **Database Connection Pool Exhausted**: The warning messages show that the database connection pool reached its maximum capacity of 10 connections (e.g., "pool at 10/10 connections, request queued"). This means no additional connections could be allocated to handle new requests.

2. **Request Queueing and Timeout**: As new requests arrive (e.g., `/orders/export`, `/orders`), they are placed in a queue because no available database connections exist. Eventually, the application times out after waiting 5 seconds for a connection (shown in `ERROR db: timed out after 5s waiting for a connection`).

3. **Application Errors**: The requests fail with HTTP 500 errors, which indicates server-side failures due to the inability to process the database operations.

### Root Cause:
The database connection pool is at capacity because either:
- There are too many concurrent requests.
- The application is not releasing database connections properly (leak).
- The database configuration has a small or misconfigured pool size.

### Recommendations:
1. **Increase the Connection Pool Size** in the database configuration to handle more concurrent requests.
2. **Review and fix connection leaks** by ensuring connections are closed after use.
3. **Add retry logic or circuit breaking** for database requests to avoid cascading failures.
4. **Monitor request rates** and implement rate limiting if necessary.

This is a common performance bottleneck in APIs with high concurrency or slow database response times.
```
<!-- /snippet -->

```bash
gglib q --file README.md "Summarize this project"
gglib q --image shot.png "What is the error?"
gglib q --remote -m <id> "Why is this test flaky?"   # on the paired machine
```

- At a terminal, once the answer is in, `q` offers to go on as a chat
  (`Continue chatting?`); `--quiet`, or input from a pipe, skips the offer.
- The question is a saved chat from the start, made before it is asked:
  a question that fails keeps what arrived of its reply, marked as stopped.
- Its file tools read the directory it was asked in, by [`chat`'s
  rule](#the-folder-it-reads): never your home folder or a system folder.
  Asked in one, it reads no files, says why on one `Files: off …` line on
  stderr (unless `--quiet`), and the model is not told of file tools. A
  `--tools` list keeps them only when it names one, as `chat`'s does.

## `chat`

An interactive session with tool access: gglib's own file tools plus any
[MCP server](mcp.md) you added. `--no-tools` for plain chat.

<!-- snippet: chat -->
```console
$ gglib chat Qwen3-4B-Instruct-2507
  starting gglib daemon…
Files: /Users/mmogr/orders-api (read-only)
Agentic chat ready. Type /help for help, /quit to exit.
Session #1 — resume later with: gglib chat --continue 1
You: Read app.py and say in one sentence what it serves.

  ⚙  Read File  app.py …
  ✓  Read File  0ms  22 lines  import io
The app.py file serves a Flask application that provides a JSON endpoint to retrieve the
latest 50 orders and a CSV export endpoint to download orders in CSV format.
  0.5 s · 89 t/s · 728 tokens reused
You: /exit
Session #1 saved. Resume with: gglib chat --continue 1
```
<!-- /snippet -->

### Conversations persist

- `--continue <id>` resumes one on the machine it ran on, and `gglib chat
  history` lists them, each model by its id and its machine.
- A turn is the chat page's, saved by the daemon: your message when you send
  it, the reply when the turn ends, with its reasoning and how it was made.
  Ctrl+C stops the run on the daemon, and a turn stopped by it or by an error
  keeps what had arrived of its reply, marked as stopped.
- The flags a session names are saved with the chat, and the daemon reads
  them on every turn, the chat page's included: the model, `--tools`,
  `--no-tools`, the tool limits, `--max-tool-iterations`, `--profile` and five
  sampling flags. `--continue` keeps what the chat saved, with what its
  command line names in its place; `-s` replaces the chat's system prompt.
- `/retry`, `/edit` and `/branch` are made by the daemon, as the chat page
  makes them: a change it would make in place while a reply is still being
  written, as one just stopped by Ctrl+C may be, it makes on a new branch.
- A model this machine does not have is refused before a chat is made.
- A chat the daemon is still replying to, for the chat page or a paired
  device, is not continued: `--continue` says the chat is running elsewhere
  and names the run, before it stores anything. Wait for the reply, or stop
  it with `gglib run cancel <run>`.
- `gglib chat export <id> [path]` writes one to the JSON file the chat
  page's Export saves: the conversation and every saved message, each image's
  bytes beside its info as a `data:` URL. Without a path it is
  `./conversation-<id>.json`; a directory takes that name inside it. An
  existing file is not replaced without `--force`. An image the store cannot
  give is in the file by its id alone, and the command says so.

### The folder it reads

The file tools, `read_file`, `list_directory` and `grep_search`, read a new
chat's folder: the directory `chat` was launched in, read-only, and nothing
outside it. The session says so once, on stderr: `Files: <dir> (read-only)`.

- A new chat's turns say that folder, as the chat page's do, and the chat
  remembers it.
- `--continue` keeps the folder the chat remembers while it is still there,
  the one the chat page chose included, wherever it is run, and the line
  names it. A chat that remembers none, or one since deleted, takes the
  directory it is continued in, as a new chat does.
- A new chat launched in your home folder reads no files, and says `Files:
  off in your home folder; cd into a project to read it, or --no-tools`.
- Nor does one launched in a system folder, which a terminal opened from the
  Start menu or as administrator on Windows starts in. It says `Files: off in
  C:\Windows\System32, a system folder; cd into a project to read it, or
  --no-tools`. The system folders:
  - Windows: the Windows directory (`%SystemRoot%`) and everything in it,
    the Program Files folders and everything in them, and the root of the
    drive Windows is on. Another drive's root (`D:\`, a mapped drive) is
    read.
  - macOS: `/System` and `/dev` and everything in them; `/`, `/usr`, `/bin`,
    `/sbin`, `/etc`, `/var`, `/private` (with `/private/etc` and
    `/private/var`, where `/etc` and `/var` lead), `/opt`, `/Applications`,
    `/Library`, `/Users`, `/Volumes` and `/usr`'s `bin`, `sbin`, `lib`,
    `libexec`, `local` and `share` themselves, not the folders in them.
  - Linux: `/proc`, `/sys` and `/boot` and everything in them; `/`, `/dev`,
    `/usr`, `/bin`, `/sbin`, `/lib`, `/lib64`, `/etc`, `/var`, `/opt`, `/srv`,
    `/home`, `/mnt`, `/media`, `/run` and `/usr`'s `bin`, `sbin`, `lib`,
    `lib64`, `libexec`, `include`, `local` and `share` themselves, not the
    folders in them: `/usr/local/src/app` is read.
- Launched in a directory deleted since, it reads none and says it cannot
  read it.
- A folder chosen on the chat page is read wherever it is, home or a system
  folder: only the folder a session is launched in is refused. To read one
  from the terminal, choose it on the chat page and `--continue` that chat.
- Under `--tools` the file tools are kept only when the list names one, bare
  (`read_file`) or as `builtin:read_file`; a list that names none gets none,
  no `Files:` line, and its directory is not read.
- An MCP server you added is not told this folder: it reads what its own
  arguments name ([mcp](mcp.md)).
- Under `--remote` the line reads `Files: <dir> on this machine (read-only;
  what is read is sent to <machine>)`, and `/draw` answers that it cannot
  draw here.

### Thinking

`--thinking on|off` is the chat page's Thinking switch, from the terminal:
the choice runs this session and the chat remembers it, on a new chat or
with `--continue`.

- The choice goes on each of the session's turns, and the daemon remembers
  it on the chat. `off` runs with a thinking budget of `0`; `on` with the
  model's own.
- Without it a resumed chat runs as it remembers.

[The two reasoning controls](../sampling.md#the-two-reasoning-controls)
explains the budget.

### Guardrails for tool calls

Local models need guardrails to finish a tool-calling task, so the loop
carries them.

- `--max-tool-iterations` caps the loop; without it, the limit a resumed chat
  saved, then the `max-tool-iterations` setting, which is the order the chat
  page and a paired device's turn follow too.
- `--tools` is an allowlist, saved with the chat; parallelism and timeout
  caps bound each step.
- The endpoint's loop guard stops a turn that repeats itself, as it does
  for every client.

### Sampling

`chat` and `q` take `--max-tokens` and `--profile`, and the chat keeps
them. A chat samples as the endpoint does, or as its profile says; the other
sampling flags are `serve`'s and `proxy`'s.

- Each turn sends `--max-tokens` as a client's budget, which the endpoint
  takes from any client.
- Each turn names the chat's profile on its model, `<id>:<profile>`, and the
  endpoint applies it whether or not it trusts clients' sampling. Under
  `--remote` the profile is the paired machine's.
- There is no `--reasoning-budget-tokens` here: `--thinking off` stops a
  chat's thinking.

### `/draw`

In the session, `/draw` lets the model draw a picture for the next message
typed, and only that one, with the daemon's image model
([gglib draw](draw.md)).

- `/draw <description>` sends the description at once as that message:
  `/draw a red fox in the snow` draws in one line. When nothing can draw it
  says why and sends nothing, and an image attached with `/image` waits
  for the next message.
- `/draw list` prints the daemon's image models, one to a line: a `*` on
  the one the next `/draw` message would draw with, its id, name and
  family, and whether it is the default, loaded, this session's choice, or
  missing a file.
- `/draw with <model>` chooses one for the session, by its id, its name, or
  a part of the name no other has, and arms the next message. A name that
  fits none or several changes nothing and is answered with the list; a
  model that cannot draw, with the daemon's reason. So a description that
  begins with the word `with` is read as a model's name: start it with
  another word.
- The choice is held until the session ends: every later `/draw` draws with
  it, and a `/draw` on its own says so. `/draw default` forgets it, and arms the next message
  with the default. A chosen model that has since
  gone, or lost a file, is never swapped for the default: `/draw` says why it
  cannot draw and how to choose again.
- The choice is said on each turn that draws, and is not saved with the
  chat; the chat model is neither told of it nor able to make it.

## `run`

A reply the daemon finishes on its own. `start` prints the run's id and
returns; `show` prints the reply so far; `list` shows the daemon's runs,
newest first; `cancel` stops one.

<!-- snippet: run-start -->
```console
$ gglib run start -m Qwen3-4B-Instruct-2507 "Summarise the builder pattern in two sentences"
run-8d44255e3d93
  Started. Read it with `gglib run show run-8d44255e3d93`.
```
<!-- /snippet -->

<!-- snippet: run-show -->
```console
$ gglib run show run-8d44255e3d93
The builder pattern is a creational design pattern that separates the construction of a complex object from its representation, allowing the same construction process to create different representations. It is particularly useful when an object has many optional components or when you want to create objects with different configurations without cluttering the constructor.
  run run-8d44255e3d93 completed
```
<!-- /snippet -->

- `start -m <model> "<prompt>"` names the model as the proxy does;
  `--follow` prints the reply as it arrives instead of the id. `show -f`
  keeps printing until the run ends.
- `start --image <path>` sends a PNG or JPEG with the prompt, and may be
  repeated. One file may be 8 MiB and all of them 16 MiB together; a file
  that is missing, is neither format or is over a limit is refused by its
  path before the run starts. The image goes inside the request and is
  stored nowhere. A model with no projector linked fails the run with the
  proxy's reason, which `show` prints.
- A run is what the chat page and a paired device start too, which is why
  `chat --continue` names one when the chat it wants is still being
  answered.

## `attachment save`

A chat stores the images it carries, yours and the ones a tool makes, in
this machine's database, and shows each as a marker with its size and the
start of its id: `[image 1024x1024 3f9a2c1e]`. A tool's images end its line
in the live turn, and `--continue` shows the last turn's. `gglib attachment
save <id> [path]` writes one to a file, as stored.

On a terminal that opens links, a marker is one: Cmd-click or Ctrl-click it
to open the image. The link points at a copy of the image in gglib's data
folder, readable only by you. A copy not shown for a week is removed the
next time a chat starts in a terminal that gets links. There is no link over SSH, inside screen or a tmux
before 3.4, or when the output is not a terminal; the marker is then plain
text. tmux 3.4 or later passes a link on only to a terminal it knows opens
them, one it gives the `hyperlinks` feature (`terminal-features` in tmux's
manual), and shows the marker alone in another.

In iTerm2 (3.0 or later), WezTerm, kitty and Ghostty, an image a tool
makes is also shown in the terminal, under the tool's line, up to 40
columns wide, and so is one you attach (`--image`, `/image`), under the
line that says what it costs. kitty and Ghostty show PNGs only. Other
terminals, and tmux or screen, show the marker alone.

```bash
gglib attachment save 3f9a2c1e
gglib attachment save 3f9a2c1e ~/Pictures/dot.png --force
```

- The id may be whole, or its first 8 characters or more. A start two
  images share is refused with how many share it, and one no image has is
  refused too.
- Without a path the file is `./<id8>.png` (or `.jpg`); a directory takes
  that name inside it. An existing file is not replaced without `--force`.

## Flags

`gglib chat --help`, `gglib q --help` and `gglib run start --help` list
every flag; the shared groups are in
[the index](README.md#flags-several-commands-share).
