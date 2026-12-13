# Screenshots

Every picture in `docs/assets/` is taken by the scripts here, from a demo
copy of gglib, so each is a picture of gglib as it is rather than as it once
was, and none shows the machine that took it. Nothing here records in CI: a
recording takes a loaded model. Run it when what a picture shows changes,
and commit the result. CI checks only that the CLI pages hold what was
recorded, and how old that is; see [CLI snippets](#cli-snippets).

```bash
./take.sh --list                  # the pictures, by name
./take.sh gui-library cli-up      # retake these
```

| Picture | Taken by | From |
|---|---|---|
| `gui-library.png`, `gui-chat.png`, `tray-dashboard.png` | `shot.mjs` | the window, in headless Chrome |
| `cli-up.gif`, `cli-opencode.gif`, `cli-model-download.gif`, `cli-proxy-dashboard.gif` | `record.py`, then `render.mjs` | a terminal session |
| `cli-remote.png` | the same, as a still | a terminal session in a container; see [The remote invite](#the-remote-invite) |
| `social-preview.png` | `shot.mjs` | `social.html`; see [The link card](#the-link-card) |

The output blocks on the [CLI reference](../cli/) pages come from the same
recorder, through `snippets.py`; see [CLI snippets](#cli-snippets).

It needs Node 20+, Google Chrome and, for the GIFs, ffmpeg
(`brew install ffmpeg`); `npm install` in this folder fetches puppeteer-core
and xterm.js. No browser is downloaded: it drives the Chrome at
`/Applications/Google Chrome.app` (set `CHROME` for another path).

## Nothing of the machine that takes them

A path gglib prints starts with the account's home folder, and an invite
spells the machine's addresses. `private.mjs` reads this machine's account
name, home folder, full name, computer names, interface addresses and git
email, and `shot.mjs` and `render.mjs` refuse to draw when the text they are
about to show, after their renames, still holds one of them: the script
exits with status 3 and writes no picture. `FORBID=a,b` adds more to look
for.

`--rename from=to` is how a path is made presentable, on both scripts
(`'from=>to'` on `render.mjs`, when the text to replace holds an `=`).
`take.sh` gives every picture the same list: the demo copy's home and this
account's become `/Users/mmogr`, and the copy's daemon port 9907 and proxy
port 9908 are shown as 9887 and 8080. So a picture shows the paths and the
ports a reader would see.

The check reads text, not pixels. For a terminal that is each pane's whole
output and what its screen holds at every frame, since a full-screen
program can draw a name in pieces. For the window it is the text Chrome
laid out, in every frame and shadow root, and the page walked as well: its
text, its fields, their placeholders and a picture's stand-in text. Both
are read on both sides of the shot, and a frame that cannot be read is
refused. Text is searched with its white space taken out as well, so a name
laid out as two pieces is still found. A picture that is only pixels, a
canvas or an image such as a QR code in the window, is not read at all:
look at a new picture before committing it.

## The demo copy

The pictures and the CLI pages' output blocks come from a gglib in a home
folder of its own, `~/.local/share/gglib-demo/home`, so your library and
settings stay out of them and nothing you do for a recording changes them.
`demo.sh` builds it:

```bash
./demo.sh            # gglib, three models, both engines, the orders-api project
./demo.sh --bare     # the copy before `gglib up` has run: one model, no engines
./demo.sh --remove   # stop its daemon and delete it
```

The copy's gglib is given that `HOME` and a daemon port
(`GGLIB_DAEMON_PORT=9907`), and no other `GGLIB_` variable: the scripts
here drop any your shell sets, since three of them name a folder. So it
keeps its data, engines and models where a default install keeps them,
under that home, and what it prints is what a default install prints:
`config paths` says `data_root_source = default`. It stores proxy port 9908
and llama base port 9600, so your own gglib can stay up on 9887, 8080 and
9300 while you record. Before `demo.sh`, `take.sh` or `snippets.py` runs a
command of that gglib that writes, it asks it where it keeps its data, its
engines and its models, and stops if any of the three is not under the
copy's home. What they do before asking stays in the copy's own folder:
`demo.sh` puts the gglib there, and `--remove` deletes that folder.

The gglib recorded is a copy of the one on `PATH` when `demo.sh` runs, or of
`GGLIB_BIN` (a path from where you stand, as `MODELS_FROM` is). It sits in the copy's `~/.cargo/bin`, and `take.sh` and
`snippets.py` put that folder first on `PATH`. The three models are copied
from `~/.local/share/llama_models` (`MODELS_FROM` names another folder), on
a Mac as clones, which take no room; `demo.sh` names the file it wants when
one is missing. Running it again adds what is missing and changes nothing
else.

A command typed at your own prompt is your own gglib's, and reaches your
own library. To run one of the copy's, from any folder:

```bash
./demo.sh run model list
```

`orders-api/` here is copied into the copy's home and committed there: a
small project whose export leaks database connections, so the opencode GIF's
last chapter has a `git diff` to show.

The pictures want the copy in this order:

1. **`cli-up`**, on a bare copy (`./demo.sh --bare`), so `gglib up`
   installs the engines on camera.
2. **The rest of the copy** (`./demo.sh`): the engines, if step 1 was
   skipped, and two larger models, for a library worth looking at.
3. **`cli-model-download`** and **`cli-proxy-dashboard`**. The first fetches
   a 1.7 GiB model so the queue monitor is on screen long enough to read;
   remove it afterwards (`./demo.sh run model remove`, and its folder), so the
   library and the snippets' `model list` stay as they were. The second
   starts the copy's daemon afresh, because the dashboard lists the
   requests of this proxy run and its height depends on how many there were.
4. **Three chats**, for the sidebar. Each `q` saves one; the one in the
   chat picture is asked from `orders-api`, so its reply reads files and
   folds two tool calls:

   ```bash
   demo=$PWD/demo.sh
   $demo run q -m 1 --no-tools "Give me a bash one-liner that lists the five largest files under the current directory, and say in one sentence how it works."
   $demo run q -m 1 --no-tools "In three sentences, what problem do Rust lifetimes solve?"
   (cd ~/.local/share/gglib-demo/home/orders-api &&
     $demo run q -m Qwen3.8-27B "Read db.py and export.py. Does export_orders give back every connection it takes from the pool? Answer in three sentences, then show only the corrected loop.")
   ```

   Rename each in the sidebar; `steps/chat.json` clicks the last by its
   title, "Connection leak in export_orders".
5. **`gui-chat`**, **`gui-library`** and **`tray-dashboard`**. The tray shot
   sends the endpoint one long request and waits for the loaded model to
   say Working.
6. **`cli-opencode`**, with opencode on `PATH`
   (`npm install --prefix ~/.local/share/gglib-demo/opencode-app opencode-ai`
   keeps it in the copy). Its steps file sets `HOME` and opencode's `XDG_*`
   folders under the copy, so neither the recording nor opencode touches
   your own setup. It starts the copy's daemon afresh: the lower pane
   follows the daemon's log, and the model's launch card lands in it when
   opencode's first request loads the model. `opencode.json` denies
   opencode its shell tool: a file listing it ran would name the account
   that owns the files, and the check would refuse the recording.

Stop the copy's daemon when you are done (`./demo.sh run daemon stop`), or
delete the copy (`./demo.sh --remove`).

## The window

```bash
./take.sh gui-library gui-chat tray-dashboard
```

`shot.mjs <url> <out.png> [steps.json] [--rename from=to]...` opens the page
and screenshots it after the steps have run: 1440×900 at 2× unless `W`, `H`
and `SCALE` say otherwise; `SCHEME=light` for the light theme. A steps file
is a list of actions: `click` (a CSS selector), `clickText` (an element
whose text is exactly this), `type`, `press`, `waitText`, `sleep`. Edit the
names in `steps/*.json` to match the library and the chats you built.
`DUMP=out.txt` also writes the page's visible text, which is how to find out
what to click next.

## Terminal GIFs

`record.py` runs a script of keystrokes against a bash in a pty and writes
what it printed, with timings, as an asciicast. `render.mjs` plays that into
xterm.js in the same headless Chrome, at 2×, and has ffmpeg make the GIF; an
output named `.png` is a still of the last frame. Pauses are cut to `--idle`
seconds, so a download or a model load reads as a beat. `record.py` says
what a step can be, including the chapter cards, the fast-forward and the
side pane the opencode GIF uses. `CASTS=<folder>` keeps the recordings
`take.sh` makes, to render one again without recording it.

A line the program printed from its start and padded with spaces to the
terminal's width keeps its width when a rename changes its length, so the
prompt after it starts at the left edge as it did. Once a program moves the
cursor, its lines are left as they are: a rename that changes a length can
then shift what a full-screen program draws, so look at such a picture. A
terminal screen that draws a QR code with no ticket
in its text is refused, since the ticket is what is read in the code's
place.

## The remote invite

```bash
GGLIB_LINUX=<folder holding the release's Linux gglib> ./take.sh cli-remote
```

An invite's ticket and its QR code spell the addresses the machine can be
reached at: its interfaces' and, once it has reached a relay, the public
address the relay saw. A picture of an invite made on your machine gives
both to anyone who decodes it. So this one is made by `remote-sandbox.sh`,
in a podman container on a network with no way out: the ticket holds the
container's address and nothing else, and the container, its network and
its identity are removed when the picture is taken. `private.mjs` refuses a
ticket that holds a public address or one of this machine's.

## The link card

```bash
./take.sh social-preview
```

`social.html` is the card GitHub shows when the repository is linked:
1280×640, the README's lead beside the chat picture, so retake `gui-chat`
first. GitHub reads the card from the repository's Settings › Social
preview, not from this file: upload it there when it changes.

## CLI snippets

Every recorded ```` ```console ```` block on the [CLI reference](../cli/) pages sits
between `<!-- snippet: <name> -->` and `<!-- /snippet -->`, and is the
recording of `steps/cli/<name>.json`: `record.py` runs it against the demo
copy, `render.mjs --text` writes what the terminal showed to
`../cli/snippets/<name>.txt`, with wrapped lines joined and the prompt
waiting at the end left off, and `snippets.py` splices each file into its
page.

```bash
./demo.sh --remove && ./demo.sh    # a fresh copy
python3 snippets.py                # every snippet
python3 snippets.py model-list q   # some
python3 snippets.py --splice       # after editing a page's prose: no recording
python3 snippets.py --check        # the pages hold what snippets/ holds
```

### A recording has a date

A recording shows the gglib of the day it was made, and it does not change
when gglib does: versions, the engine's build, the library and the dates in
a block are that day's. So `snippets.py` writes the gglib and the day of each
recording to `../cli/snippets/recorded.json`, and the splice writes what that
file says into [`docs/cli/README.md`](../cli/README.md), between
`<!-- recorded -->` and `<!-- /recorded -->`, where a reader sees it.

Two checks read it, and neither records anything:

- `snippets.py --check` fails when a page's block or the dated sentence
  differs from what `snippets/` holds, the page has no place for that
  sentence, a recording has no date, or one has no steps file to record it
  again with. `make enforce` runs it, so it fails any pull request.
- `snippets.py --check --max-age-days 30` also fails when the oldest
  recording is older than that. CI runs it on a release's pull request
  only (a branch release-please opens), where the pages are about to ship;
  a pull request that cannot record is not failed for age.

When the second fails, record them all again and commit. Do it on a fresh
copy, so the library's ids read 1 to 3 and `proxy trips` shows that day
only. Read each block before committing it: a model's answer is part of the
recording, and one can be a refusal, or a reply cut off before it says
anything, which is a reason to record that block again.

### What a steps file wants

The steps files use the demo copy above. The ones that ask a model (`q`,
`q-pipe`, `chat`, `run-start`, `benchmark-compare`) ask the copy's small
model, `Qwen3-4B-Instruct-2507`; `benchmark-compare` asks `Qwen3.8-27B`
after it, and `up-again` shows the model `gglib up` picks, which in this
copy is `Qwen3.8-27B`. `mcp` adds a filesystem server to the copy with
`npx`, and `model-search` asks the Hub.

`run-show` shows the run that `run-start` started: its steps file names the
id as `<<run-start:run-[0-9a-f]+>>`, the first match of that pattern in
`run-start`'s recording. So `run-start` is recorded in the same pass, first,
whether it was asked for or not, and when it fails `run-show` is not
recorded. The blocks that show what the copy has done (`benchmark-compare`,
`up-again`, `proxy-trips`, `daemon-status`) are recorded last, in that
order. A recording that fails, or that `render.mjs` refuses, is named at
the end; the others are still spliced.

The gglib recorded is the copy's alone: another one on `PATH` is hidden for
the recording, its folder stood in for by one in the copy that links to
everything else in it, so `config paths` lists what the copy has.

The renames are in `snippets.py`: the copy's home and this machine's become
`/Users/mmogr`, and the copy's ports 9907, 9908 and 9600 are shown as 9887,
8080 and 9300, the ports a default install has.
