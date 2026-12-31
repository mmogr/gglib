# Remote access

`gglib remote` puts one machine's models on another. The desktop keeps
running gglib as it always has; the laptop gets a loopback port that *is* the
desktop's proxy, over a connection the two machines make directly to each
other — end-to-end encrypted, with no account, no VPN, and no third party
that can read a request. [ADR 0012](adr/0012-the-remote-tunnel.md) has the
reasoning; this page has the commands.

```bash
# On the desktop (the machine with the models):
gglib remote enable --invite
#   → shows a ticket and a six-digit code, once, for two minutes

# On the laptop, within those two minutes:
gglib remote join <ticket>-<code>
gglib model list --remote
#   → the desktop's models, each by its id there
gglib q --remote -m <an id from that list> "What does this error mean?"
```

That is the whole first pairing. Afterwards the laptop remembers both the
ticket and the key it received, so the next session is
`gglib remote join` with nothing after it — and it stays that way across
restarts on both machines, because the desktop keeps its endpoint key.

The laptop stores one pairing. Joining a second desktop with its
`<ticket>-<code>` replaces the first, and `join` names the machine it
replaced; reaching the first desktop again takes a fresh
`gglib remote invite` there.

Every surface on the laptop shows the desktop by its name: the first label of
the desktop's host name (`desk` for `desk.local`), which the desktop gives on
its `/v1/models` and the laptop reads each time it connects, so a desktop
renamed to another plain label is shown by its new name from the next `join`.
The ticket's fingerprint stays the desktop's identity, which is what is
compared, and is not shown. A desktop that gives no name, or gives a host name
that is not a plain label, keeps the last name it gave; one that has never
given one is shown as "the paired machine". Pairing tells the desktop the
laptop's own name the same way, as the name `gglib remote list` shows the
device by there.

To pair a second device later, `gglib remote invite` on the desktop: it
offers another code against the tunnel that is already up, so nobody else
loses their connection. `gglib remote list` shows what is paired and
`gglib remote forget <id>` retires one of them.

`--invite` is there because `enable` on its own is a switch: it turns this
machine on and hands nothing out. Every device gets a key of its own, minted
when you invite it, so pairing is a separate act from being reachable — see
[A key per device](#a-key-per-device).

## The two sides

Both sides live in the gglib daemon, so both survive the terminal that
started them. They differ in what comes back afterwards: the desktop side is
a switch and a restart puts it back, with the same endpoint key, the same
ticket and the same paired devices; the connecting side is not, and the
laptop dials again from the pairing it stored.

### The desktop: `enable`, `invite`, `list`, `forget`, `status`, `disable`

`gglib remote enable` starts the proxy if it is not running and puts the
tunnel in front of it. On its own it hands out nothing: it prints the ticket
and says the machine is reachable, and that is all. Adding `--invite` also
mints a key for one new device and a six-digit code that hands it over once,
shown in the terminal's alternate screen — a QR code, the ticket, the code,
and the id of the device it is for — the way `less` shows a file: leaving
the screen restores the terminal, and nothing is left in the scrollback. The
screen goes away by itself the moment a device pairs, the code expires, or
the invite is withdrawn on this machine. `--no-qr`, or a stdout that is not
a terminal, prints the pairing as plain text instead.

A restart never invites. The daemon brings the tunnel back up with the flags
you enabled it with, minus this one: a code nobody is watching for is a live
code nobody spends, on a ticket that no longer changes between sessions.

`gglib remote invite` is the same offer without the switch, for every device
after the first. It needs the tunnel up, and waits for one the daemon is
putting back after a start. It leaves it exactly as it was — the flags, the
ticket, and every device already using it — so pairing a second machine
costs nobody else their connection. It takes `--no-qr` and
nothing else; to change the flags, `disable` and `enable` again.

`gglib remote list` shows what this machine has issued a key to, and
`gglib remote forget <id>` retires one of them. A row that reads
**"invited …, never joined"** is a code that was offered and never redeemed:
the key was minted and never transmitted, so in the ordinary case nobody
holds it and forgetting it is tidying rather than revocation.

Ordinary, not certain. The marker that says a device redeemed is written by a
background task and can be lost — to a crash between the redemption and the
write, and to any row a build older than this one wrote for a device that
paired and never made a request. Such a row reads as never joined when it was
not. The list errs this way on purpose, because the other direction would
call an unspent invite a device; but it means `forget` on a row you do not
recognise is a revocation you should be willing to make, not merely tidying.

A device that redeemed its code also says which endpoint it paired from:
the fingerprint of the endpoint the code was redeemed from. The device's key
is pinned to that endpoint: presented from any other machine it is refused as
a wrong key is. A device paired before keys were pinned, or one that has lost
its endpoint key, is listed as not admitted and has to be paired again, after
`gglib remote forget` here if it pairs from the same endpoint. gglib's own
`join` keeps an endpoint key for each machine it joins (see
[The laptop](#the-laptop-join-disconnect)), and ggchat keeps one for each
machine it pairs with from 0.3.1, so a laptop or a phone presents the
fingerprint it paired from each time it connects here, for as long as it keeps
that key. A laptop that paired from a gglib that kept no such key has to be
paired again. A row whose redemption was not recorded shows none.

```console
$ gglib remote list
  ID            DEVICE
  dev-4e5f6a7b  Matt's MacBook  (last seen 4m ago · paired from 3ca82708b995)
  dev-0a1b2c3d  Matt's iPhone  (no requests yet · paired from 91d0e4f2a6c8)
  dev-9c2b77f1  —  (invited 3d ago, never joined)

  Retire one:  gglib remote forget <id>
```

Which MCP servers paired devices' chats may use is not a flag of `enable`:
each server says so itself. `gglib mcp allow-remote <server>` opens one and
`gglib mcp deny-remote <server>` closes it again, at any time, from a
device's next run, and `gglib mcp list` shows each server's `Remote`. None is
open by default. `/mcp` itself is never reachable through the tunnel; see
[What the other machine can reach](#what-the-other-machine-can-reach).

| Flag | Effect |
|------|--------|
| `--relay URL` | Use a self-hosted iroh relay instead of the public ones. |
| `--no-discovery` | Do not publish to or resolve through n0's discovery service. The ticket then carries only the paths it was minted with, and stops resolving for good the moment the machine changes network. Advanced. |
| `--no-qr` | Plain text; no alternate screen. |
| `--invite` | Also mint a key for one new device and a code that hands it over, so a first run is one command. Afterwards, `gglib remote invite`. |

### You pair once

`enable` is a switch, not a session. It stays on until you run `disable`,
including across reboots: the daemon brings the tunnel back up at startup with
the same flags you enabled it with, and the machine keeps the same endpoint
key — so its ticket is the same ticket, and a device that paired yesterday
still works today.

Putting the tunnel back takes a daemon a few seconds after it starts, and a
command that arrives meanwhile waits for it rather than being refused.
`gglib remote enable --invite` or `gglib remote invite` typed then gets a code
on the session that came back, and a plain `gglib remote enable` is answered
by that session. Flags passed with a command that waited do not apply to it:
the session keeps the ones it was enabled with, and `disable` then `enable`
changes them. If the tunnel is still not back after twenty seconds, the
command says so and asks you to wait.

The tunnel also comes back after a restart of the proxy it fronts. Stopping
the proxy takes the tunnel down with it, because a running tunnel cannot be
moved to a new listener. Start the proxy again and the daemon puts the
tunnel back — it looks every five seconds — with the same flags, on the same
ticket, and with no code: a device that was paired needs no pairing again.
A command does not wait for this the way it waits at startup: `gglib remote
enable` typed in the seconds it takes is refused with `remote access is
already being enabled`, and `gglib remote invite` with `remote access is
still coming up`; run it again once `gglib remote status` shows the ticket.
Putting the tunnel back never starts the proxy, whether you stopped it or it
crashed, so the tunnel comes back once the proxy is started again and not
before. Stopping the proxy is therefore not how to switch remote access off:
`gglib remote disable` is, and a proxy that comes back after a `disable`
brings no tunnel back with it. The daemon also leaves the tunnel down, with
the switch on, when arming fails with the proxy running, and when the proxy
comes back demanding no key with none stored — which is what turning local
authentication off leaves behind (see
[How it stays private](#how-it-stays-private)). Its log says why, and the
daemon does not try again while it runs: `gglib remote enable` does, and
`gglib remote disable` switches remote access off.

The key lives at `<data root>/data/remote_identity`, created `0600` and refused
if anything else can read it. `gglib remote status` prints the path.

**Deleting that file retires the address, not the keys.** It is deliberate
rather than accidental, which is the change: this used to happen at every
reboot, re-pairing every device as a side effect nobody asked for. It takes
effect the next time the tunnel comes up — a restart of the daemon or of the
proxy, or `disable` then `enable` — and every device then needs the new ticket
to find the machine.
It revokes nothing: the device keys the roster lists are put back on the new
tunnel, so the old key still opens it for any client that presents one with
the new ticket. `gglib remote join` asks for a fresh code instead, and pairing again
mints a second key while the first stays admitted. To cut a device off, use
`gglib remote forget <id>`.

Two things worth knowing about the trade:

A lasting endpoint key is a lasting name. A machine publishing to n0's
discovery service announces the same name every day, so anyone watching
discovery can tell when it is up. That is a presence leak and it is the price
of pairing once.

`--no-discovery` avoids it and costs more than it used to. Discovery is what
turns an endpoint name back into an address after the machine changes network;
without it the ticket carries only the paths it was minted with, and now that
the ticket lasts, "stops resolving" means for good rather than until the next
`enable`. Paired devices then need a new pairing.

`gglib remote status` shows both sides: whether the tunnel is up, the ticket's
fingerprint (never the ticket), the machine this one has joined by its name,
whether the code is still live, which peers are connected and by what path,
and how many requests this machine has *served* through the tunnel. That last
number is counted where the requests arrive, so it is printed only on the
machine that is serving; the connecting side has nothing to count and is told
to read the number over there rather than shown a zero of its own.
`gglib remote disable` takes the tunnel down; nothing answers the ticket until
the next `enable`, which brings the same one back. With no daemon running,
`disable` switches remote access off in settings instead, so the next start
does not put the tunnel back, and says so.

The desktop's GUI has the same controls in its **Devices** place: Share with
my devices, Invite a device, whose sheet shows the ticket and code with a QR
code until a device joins or the code runs out, and Stop sharing. Devices may
use it, in an opened tool server row under Settings › Tools, sets the same
flag `allow-remote` does, and the Devices place lists the servers it shares.

### A key per device

Every device that pairs gets a key of its own, minted on the desktop at the
moment you invite it and never shared with another device. The tunnel edge
holds them by name and admits nothing else.

That is what makes losing a laptop survivable. Under one shared key the only
revocation was rotating it, which cut off every device at once and made
re-pairing all of them the price of retiring one. Now retiring a device stops
that device and nothing else, and **rotating `proxy_api_key` un-pairs
nobody** — a rotation changes only what the tunnel presents to the proxy on
the far side of the edge, which no device ever sees.

The desktop keeps two records, in two places, on purpose:

* **The keys** are in `<data root>/data/remote_devices`, beside the endpoint
  key and with the same `0600` posture, and not in settings, whose output is
  what people paste into bug reports.
* **Everything readable about a device** — the id the edge knows it as, what
  it called itself, when it joined, when it was last seen, and which endpoint
  redeemed its invite — is in settings, where nothing about it is secret.

**Retiring a device stops admission, not delivery.** The edge refuses that
device's key from the next request onward; a response already streaming to it
runs to completion. If what you need is for a machine to stop answering *now*,
that is `gglib remote disable`.

**A device id is not a secret and is not private.** It travels as a header on
every request the device makes and lands in logs at both ends. The name a
device calls itself is a label for you to read, and nothing is granted on the
strength of it.

**Pairing is for machines that have not paired.** A device that already holds
a key is refused by the pairing route before its code is read, so one that
has been compromised cannot burn the invite you are typing, or trade it for a
second identity that would outlive the first being retired.

**Pairing a second device never disturbs the first.** `gglib remote invite`
— and `enable --invite` against a tunnel that is already up, which does the
same thing — offers a code against the live session rather than refusing. It
leaves the flags alone —
changing `--relay` still means `disable` and `enable` again, and the ticket is
the same one afterwards. The MCP servers open to devices need neither: they
change at any time.

**Upgrading keeps the servers `--allow-mcp` opened.** `--allow-mcp` used to
name the servers a session opened, in a list kept apart from them. The first
start of this build flags each server that list named on its own row, once,
when remote access was on, and only a name exactly one server has, when that
server is stdio.
`gglib remote enable` no longer takes `--allow-mcp`; run
`gglib mcp allow-remote <names>` instead. A machine enabled with the older
`/mcp` switch still comes back with no MCP server open.

**Upgrading breaks existing pairings, once.** A machine that paired before
per-device keys holds the old shared key, and the edge no longer admits it.
Invite each device once and they are back; nothing else about the machine
changes, and the ticket is the same ticket.

### The laptop: `join`, `disconnect`

`gglib remote connect`, this command's old name, is gone, and so is
`POST /api/remote/connect`. A pairing you already have is unaffected.

`gglib remote join <ticket>-<code>` binds a loopback port that is now the
desktop's proxy, waits up to twenty-five seconds for the desktop to answer,
then presents the code to the desktop's tunnel edge for its API key and stores
the key and the ticket. It prints the port. The waiting is in that position
on purpose: the port is bound before anything has reached the far machine,
and a code presented down a pipe that reached nobody is spent for nothing.
Later, `gglib remote join <ticket>` uses the stored key, and
`gglib remote join` with no argument dials the stored ticket.

**The port stays put.** The first connection binds `8180`; every later one
tries the port the pairing was last reachable on, so a client you pointed
at `http://127.0.0.1:8180/v1` once stays pointed at the desktop. Stable, not
fixed: if something else has taken that port, `join` binds the next free
one, says so, and remembers *that* one instead. `--port` pins it, and is
remembered the same way.

**The port stays bound while the desktop is away.** A desktop that reboots,
sleeps, or changes network does not end the connection here: the port keeps
answering, with `502 tunnel_unavailable`, and the tunnel keeps dialling — for
as long as the connection is up, with a backoff, and with a nudge to rebind
its socket — a minute apart at the closest, and further apart when a dial
takes longer — in case this laptop changed network while suspended.
After thirty seconds of that, `gglib remote status` says **away** and for
how long, and the Devices place *Away since* the time it went, rather than
"connected" over nothing; when the desktop answers, they say so. Nothing
needs typing at either end. Only
`gglib remote disconnect`, or this daemon stopping, ends the connection.

**The laptop keeps an endpoint key for each desktop it joins**, so the desktop
sees the same endpoint each time this laptop joins it. The key is at
`<data root>/data/remote_join/<fingerprint>`, named by the fingerprint of the
desktop's ticket, so a desktop that moves to another address keeps its key
here. It is a different file from `data/remote_identity`, the key this machine
*serves* with, because a machine can serve and join at once. Before every
dial, `join` makes the directory `0700` if it is not there, and takes group
and other access away from it if it is; modelpipe mints the key `0600` the
first time a dial needs it, and every later dial, after a `disconnect` or a
daemon restart, reads it back. Windows has no modes to set, so there both
take the permissions of the directory they are made in. A key that cannot be
used — not a key, readable by others, or not a regular file — refuses the
join, and is left as it is. A first key that cannot be written, on a full
disk for example, refuses the join too, and so does a directory that cannot
be made; the message says what stopped it (see
[Troubleshooting](#troubleshooting)). Deleting a key makes the next `join`
mint another, which the desktop sees as a new endpoint.

A lasting key is a lasting name here too. The relay a join goes through, and
n0's discovery service while discovery is on, see this laptop under the same
name each time it joins that desktop, as they see the desktop.
`--no-discovery` keeps it out of discovery.

| Flag | Effect |
|------|--------|
| `--port N` | Bind this loopback port, and remember it, instead of the last one used or `8180`. |
| `--relay URL` | This side's self-hosted relay. |
| `--no-discovery` | Dial only the paths the ticket carries. |

`gglib remote disconnect` closes the port; the desktop and the stored pairing
are unaffected. Typed while a `join` with a code is still pairing, it answers
at once, but the pairing runs on for up to fifty-five seconds, because
stopping it part way could spend the code for nothing; if it finishes, `join`
says this machine holds the key, and `gglib remote join` with no argument
connects. Stopping the *desktop* from the laptop is not a `remote`
command at all: it is `gglib daemon stop --remote`, the same command that
stops the daemon here, pointed at the other machine. It stops that daemon
through the tunnel — proxy, models, downloads — and then disconnects, and it
asks you to type `shutdown` first, because nothing can start that daemon
again from the laptop. `--yes` skips the question for scripts; with no
terminal to ask, nothing is stopped and the command says to pass it.

`gglib config reveal remote-pairing.api-key` prints this laptop's
device key on stdout, and nothing else, for a client that is not gglib (see
[Using it](#using-it)). The warning that it is a secret goes to stderr; with no
pairing stored it exits 1. `gglib config show` says only whether the
key is held.

## Using it

**gglib's own commands** take `--remote`, one flag that means the same
thing everywhere it is accepted: do this on the machine this one is paired
with. Only the commands below take it, so it goes after the command it is
for, and `--help` shows it there and nowhere else:

```bash
gglib q --remote -m 7 "Summarise this" < notes.md
gglib chat --remote qwen3
gglib chat --remote            # the same machine, the same model, remembered
```

`q` names the model with `-m`; `chat` names it as the positional and has no
short flag for it. With `--remote` the model is looked up on the desktop,
not here: by its id there — `gglib model list --remote` on the laptop is the
list to choose from — or by its name, against the desktop's catalogue and
profiles. The desktop answers once, before the turn starts, with the model it
means. The banner names it as `qwen3 (7) on desk`, and the turn sends its id,
`"model": "7"`, so another model of the same name there cannot answer it. A
model the desktop does not have is refused then, before any turn. Name it the
first time; after that `--remote` remembers the model you last asked that
machine for — per pairing, by its id there — and a turn that names none uses
it. Before anything is remembered, a turn that names none is refused here
with a sentence that says so, rather than answered `404 Model '' not found`
from the other end.

A bare id always means this machine, and is never sent anywhere else. While
the laptop is paired, an id or name it does not hold says where to look
instead: `gglib chat 7` with no model 7 on the laptop answers `no model 7 here;
desk's models need --remote (gglib model list --remote)`. `serve` and `model
inspect` say the same.

A `{model}:{profile}` suffix travels with the name and is resolved by the
desktop against **its** profiles, which are the ones that govern how it
samples — `gglib chat qwen3:coding --remote` sends `"7:coding"`. A suffix the
desktop does not know comes back as a 404 listing the profiles it has.
`--profile` is refused with `--remote` for the same reason: it names a
profile configured on the laptop, and there is no way for it to reach the
machine that would apply it.

**An image goes with a turn.** `gglib q --remote --image shot.png "What is
the error?"` and `gglib chat --remote --image diagram.png` attach a PNG or a
JPEG as they do without the flag
([Images](../crates/gglib-cli/README.md#images)). The file is stored on the
laptop, under the hash of its bytes, and the laptop's message names it by
that id. The bytes leave only in the request to the desktop's model, as an
`image_url` part, the form any OpenAI client sends. The whole chat is sent
again each turn, so its images cross the tunnel again each turn: at most
16 MiB of image bytes a request, refused on the laptop before anything is
sent. The laptop does not ask whether the desktop's model reads images. The
desktop's proxy does, and refuses a model with no projector before it loads
it, `400 model_cannot_read_images`; the laptop shows that sentence, with the
command that links a projector, to be run on the desktop.

**Files are read here.** `gglib chat --remote` reads files in the
directory it was launched in on the laptop, as it does without the flag
([`chat`](cli/chat.md#chat)), and a chat page's chat with the desktop's
model reads the folder chosen on the laptop: the agent loop, and so the file
tools, run on the laptop. What they read goes to the desktop's model as part
of the chat, with the folder's path, and so reaches the desktop's logs; the
session's line says so, `Files: <dir> on this machine (read-only; what is
read is sent to desk)`. A paired device's turn on one of the desktop's chats
gets no folder: no route lets a device name one, and a folder the desktop's
page chose for a chat is neither read for the device's turn nor sent to the
device when it opens that chat.

**A chat resumes on the machine it ran on.** Each conversation stores its
model by machine and by id there, and `gglib chat --continue <id>` goes back
to it: a chat that ran on the desktop resumes on the desktop without
`--remote`, and says so, and refuses `--port`, which names a server on the
laptop; one that ran on the laptop refuses `--remote`, an older one that
stores only its model's id there included. After joining a
different desktop, a chat that ran on the first one is refused, rather than
sent to whatever has its id on the new one. A model named on the command line
follows the flag, as does a conversation that stored no model, and the
conversation then stores that model; a chat whose model has left the laptop's
library says so, and continues once another is named. `gglib chat history`
shows each as `qwen3 (7) on desk` or `qwen3 (3) on this machine`.

**`gglib model list`** without `--remote` ends, while the laptop is paired,
with one line on the desktop: `Paired with desk (direct). Its models: gglib
model list --remote`, `desk: away 2m`, or `desk: not connected`. It is said
from what the laptop already knows, the stored pairing and its daemon's
connection; nothing is asked of the desktop, so the list never waits on the
tunnel. It prints on an empty library too, which is a laptop's usual case.

**What `--remote` reaches** is the *use* side of the desktop, and the line
is: you can use what is on that machine, and you cannot change what is on
it.

| Command | With `--remote` |
|---|---|
| `chat`, `q` | A turn on the desktop, as above: the model resolved there once, then sent by its id. |
| `serve <model>` | Have the desktop load the model now, so the first turn does not wait. Only the model's id or name and a numeric `--context-size` travel. |
| `draw "<prompt>"` | Draw with the desktop's image model, `-m` naming one of its ids or names, and save the pictures on the laptop. Without `-m` the desktop's default draws. |
| `model list` | The desktop's catalogue as its proxy publishes it, one row per model: its id on the desktop, its name, the context it would be served with, and the profiles it can be asked for with. A turn names one as `<id>` or `<id>:<profile>`. |
| `model inspect <model>` | Everything the desktop stores about one of its models, as its own inspector shows it, but for the paths of its file and its projector on its disk; then the command that chats with it. `--json` prints the same detail. |
| `proxy dashboard` | The desktop proxy's live dashboard, through the tunnel. |
| `proxy cache-clear` | Clear the desktop proxy's prompt cache. |
| `daemon stop` | Stop the desktop's daemon. Asks you to type `shutdown`; `--yes` for scripts. |

Every other command is about this machine — `model download` and `model remove`
change what is on a machine, and that is done at the machine; `config`
writes settings; `remote` manages the pairing itself — and refuses the flag
with a sentence naming what it does reach, rather than ignoring it or
answering with clap's "unexpected argument".
`proxy stop --remote` is refused with its own sentence, because the far
proxy is what carries the request; so are `web --remote` and `gui --remote`,
because the page they open already lists the desktop's models beside this
machine's. [ADR 0013](adr/0013-the-target-is-a-value.md)
and [ADR 0028](adr/0028-remote-is-declared-on-each-command-that-reaches-the-paired-machine.md)
have the reasoning.

**The GUI's library** lists the desktop's models after this machine's, in a
group headed *On desk*, by the desktop's name, and whether it is reached right
now, so a model both machines have is two rows that cannot be confused, and
the library's search matches them as it matches this machine's. The rows are
read through this machine's daemon,
which adds the key, while the desktop is connected and answering: again when
it comes back, on each new connection, and when the window regains focus.
While it is away, or a read fails, the last rows stay, the heading saying
*Away* while it is, as they stay while a new connection has not yet said which
machine answered; a disconnection clears them. A read that is slow or fails never
holds up or empties this machine's rows.

Picking a desktop row opens its inspector instead of this machine's: what the
desktop stores about the model, without the paths of its file and its
projector on its disk, and only what `--remote` allows on a model there —
*Chat* and *Load*. Nothing that changes it (edits, tags, removing it, or
loading or unloading it here) is offered, and the native Model menu's Load,
Unload and Remove from Library… have nothing selected while a desktop row is,
so they cannot act on a model here that shares its number. A model
the desktop is serving says *Loaded on desk*, in place of *Load on desk*,
which has the desktop load it now so the first turn does not wait, and reads
it again when it lands. While the desktop is away both buttons are disabled
and a line says why; while its rows could not be read, a line says so with
*Retry*. The inspector's Details also show the command that does the same
from a terminal here, `gglib chat <id> --remote`, since that id without the
flag is this machine's.

*Chat* opens a chat with the desktop's model: the conversation is this
machine's, the agent loop runs here, and each turn is sent to the desktop by
the model's id there, so no other model of its name answers. The composer
names the model as text, `qwen3 on desk`; there is no log here (it belongs to
a process on the desktop) and no model picker, because a chat's machine is
fixed. The conversation is made for that model, and every run
keeps it on the conversation by its machine, so a paired device's turn on it
is refused rather than answered by a model here, and `gglib chat --continue`
goes back to the desktop. A new chat's model picker lists the desktop's
models too, and picking one opens a chat on it; a saved chat with a model here
lists them greyed, with why: a run on another machine than its chat's is
refused, `409 conflict`. Pair with a different desktop and a chat, a pick or
a row held for the first one is dropped, because its ids name other models
on the second. Leaving the chat leaves the desktop's model and the tunnel
up, as leaving a local chat leaves its model loaded.

**The desktop's own chats** are in the sidebar too, once joined: *On desk*,
by the desktop's name, at the foot of Chats, lists, opens and
carries on the desktop's chats live through this machine's daemon, which adds
the key, and the desktop runs and saves each reply, so nothing of them is kept
here but their "New" marks. A chat there is started, renamed, edited or
deleted only on the desktop, and a question not sent from here says above it
where it came from.
One thing of such a chat can be changed from here: its Thinking choice, by the
composer's Thinking switch, which the next message sent carries to the
desktop ([Thinking](clients.md#thinking)). The switch is there only when the
desktop lists the chat's model as one that thinks, so a desktop whose gglib
predates the choice shows none and is never sent the key.

**Any other OpenAI-compatible client** on the laptop can be pointed at the
port `join` printed, `http://127.0.0.1:<port>/v1`, with this laptop's
device key as its API key. The port does not add the key for you — that is
deliberate; see [Why the port does not inject the key](#why-the-port-does-not-inject-the-key).
The key is the one this laptop was given when it paired — its own device
key, not the desktop's `proxy_api_key`, which never leaves the desktop.
`gglib remote status` here says whether this machine holds one, and
`gglib config reveal remote-pairing.api-key` prints it, alone, so a
script can hand it on:

```sh
curl -H "Authorization: Bearer $(gglib config reveal remote-pairing.api-key)" http://127.0.0.1:8180/v1/models
```

The per-client recipes in [clients.md](clients.md) apply unchanged apart from
the port and the key.

## How it stays private

**The connection is end-to-end encrypted and the relay cannot read it.** The
tunnel is [modelpipe](https://github.com/mmogr/modelpipe) over iroh: QUIC
with TLS 1.3, keyed to the two machines' identities. When a direct path
cannot be hole-punched, a relay carries the packets — and sees ciphertext,
who is talking to whom, and how much. Never content. `--relay` moves even
that to a server you run.

**Two doors, two different keys.** A request arriving through the tunnel is
checked twice, and the checks are no longer the same check. At the edge it
must present a key the desktop issued to *that device*; nothing else is
admitted, the desktop's own `proxy_api_key` included. Past the edge the
tunnel replaces the device's key with the desktop's, so what reaches the
proxy is the credential the proxy demands and the device key stops at the
edge — a device never holds anything that would open the desktop's loopback
proxy.

That second check can therefore no longer refuse a tunnelled request on its
own: it is validating a header the tunnel wrote microseconds earlier. What
stands in its place is a check that the edge named a device at all. Only a
named key makes it do so, and the edge admits no other kind, so the check
refuses only a request whose markers were forged by a client that reached the
proxy directly, with `403 device_not_paired`. A pairing code is not a key: the
edge answers it on its own pairing route, and refuses it everywhere else with
`401`, like any key it does not hold.

Rotating the key on the desktop (`gglib config set
proxy-api-key <key>`) reaches the running tunnel within two settings-cache
windows, about ten seconds, and changes only that last hop. No device has to
re-pair, though a request made inside that window can be refused.

**A device that is refused says so flatly.** `invalid or missing bearer
token` is what the tunnel writes when a key is not admitted — naming nothing,
because at that point the tunnel is all that has looked at the request. That
is what a *third-party* client pointed at the loopback port sees. gglib's own
turns do not stop there: the daemon reads the refusal's `invalid_api_key`
code and says which machine refused and what to do about it. The cause is no
longer a rotation, which un-pairs nobody; it is that the desktop has retired
this device, or that the two are mid-rotation and the edge has a stale
credential for the proxy — that one clears itself within a few seconds.

**The key is not something to type in.** `gglib config set` refuses
`remote-pairing`, and that is deliberate rather than missing: the laptop's copy is
written only by `gglib remote join`,
which redeems a code and stores the key *together with the ticket it came
from*. A hand-set key could name a machine the stored ticket does not, which
is exactly the desync — connected, holding the wrong machine's key, every
request refused — that keying the record by ticket fingerprint exists to make
impossible. `scripts/check_settings_surfaces.sh` records the exemption with
that reason. Pair again instead; it is one command on each side.

**Pairing moves a one-time code, not the key.** The six-digit code is
answered by the tunnel edge itself and never reaches this machine's proxy.
It lives two minutes and dies on first use, and each endpoint that presents
it gets three tries before the edge locks that endpoint out of it. It is
useless without the ticket, which is the only way to reach the edge that
answers it. The key it buys is minted for this one device and travels once,
inside the encrypted tunnel, in exchange for that code. A wrong code, a spent
or expired one, and a locked-out endpoint all get the same refusal. Somebody
who mints enough endpoints to keep guessing ends the invite instead, and this
machine logs it as burned. [The ADR log](adr/log-0012.md) keeps the history
of this paragraph's earlier corrections.

A laptop on gglib 0.18 or a phone on ggchat 0.2.4 cannot pair with a desktop
running this version, because they send the code as a key, which the tunnel
edge refuses before the proxy sees it; they report that as a refused pairing
code. A device either of them has already paired keeps working. Nor can a
laptop on this version pair with a desktop still on gglib 0.18: that desktop's
edge spends the code on the attempt and its proxy has no route for it, so the
request comes back HTTP 404 and `join` names that status and says to update
the desktop. Any other status is reported without blaming a version: 404 is
the only one anyone has traced to a mechanism, and sending an operator after a
desktop that may already be current wastes their time.

**The daemon's API asks for its token, on loopback too.** The socket at
`127.0.0.1:9887` is the machine's boundary, not yours: any process on the
machine can open it, another account's included. Through `/api` such a process
could switch the tunnel on and mint itself a device key the edge admits until
`gglib remote forget` retires it, register an MCP server whose command then
runs as you, or rewrite settings. So every `/api` route answers only the
daemon's token, and refuses anything else with `401` and a sentence that says
how to get it; `/health` stays open. The token is a random secret the daemon
mints at every start, in `<data root>/data/daemon_token`, readable only by its
owner: a new one each time, so a token something captured while the daemon was
down, by answering on its port, dies at the next start. `gglib` on this machine
reads the file for each command and sends it; the desktop app reads it for
each request of its own and hands it to its window; the dashboard gets it from
the link `gglib web` prints, `http://127.0.0.1:9887/#token=…`, and opens in your
browser (`--no-open` only prints it). The page takes it out of the address bar
and keeps it in the browser for that page's origin, so a bookmark works until
the daemon next starts, and after that the link has to be opened again. That
closes the API to another account on the machine, which can read neither the
file nor the database. It does not close it to code running as you, which can
read the file as it can read the rest of gglib's data directory. The
daemon takes nothing else: the proxy's key does not open it. Opening the link puts it on the
launcher's command line, which any account can list with `ps`, for the moment
the launcher runs: on macOS that is
`/usr/bin/open` until LaunchServices takes the link, after which it travels to
the browser by Apple Event; on Linux, if the browser was not already running,
it is the browser itself, for as long as it runs. The link then lands in the
browser's history like any pasted link. On a machine shared with other
accounts use `--no-open`, or accept that they could learn a token that dies at
the next daemon start.

**A web page is not such a process.** Your browser opens that socket for any
site you visit, but it says which site is asking, in `Origin`. Any request to
an `/api` route but a `GET`, `HEAD` or `OPTIONS` from another site is refused
with `403 ORIGIN_NOT_ALLOWED`, so a page cannot switch the tunnel, mint an invite,
disconnect, stop the daemon or touch the llama.cpp install. A site counts as
another unless it is the daemon's own or on the daemon's CORS list, so a page
that names any origin but the daemon's own may change something exactly when
the daemon's CORS lets it read the answer. The desktop
app (`tauri://localhost`, and `http://tauri.localhost` on Windows) and the dev
server at `http://localhost:5173` are on that list; the dev server opened under
another name, such as `127.0.0.1:5173`, is not, and its changes are refused. The
dashboard the daemon serves passes under any name the daemon answers to; the
CLI and other programs send no `Origin` and pass. `Origin: null` is refused,
and so is a request with no `Origin` marked `Sec-Fetch-Site: cross-site`. The
proxy on `:8080` holds the same line against its own CORS, which lets pages on
`localhost`, `127.0.0.1` and `[::1]`, on any port, and the desktop app read, so
a page elsewhere cannot run a turn, load a model or clear the cache through it
either. Nor can a browser extension: its origin, such as
`chrome-extension://…` or `moz-extension://…`, is not among them, so the proxy
refuses its changes even where the extension may read the answer, and no
setting admits one. Whatever serves a page on `localhost` is a
process, the case above.

**One identity, kept.** `enable` reuses this machine's stored endpoint key, so
the ticket is the same ticket every time and a device pairs once rather than
every session. `gglib remote disable` stops answering — the ticket reaches
nobody while the tunnel is down — but it does not revoke anything: `enable`
brings the same address back. Retiring one device, with `gglib remote forget`,
is the revocation. Deleting the endpoint key, which `gglib remote status`
prints the path to, retires the address and revokes no key: a device that
learns the new ticket and still holds its key is admitted. What a lasting
name costs in return is under [You pair once](#you-pair-once) above.

**Enabling puts the key on the local proxy too.** The tunnel and the proxy
are one listener, so enabling remote access makes the desktop's own loopback
proxy require the API key from then on — and disabling does not take that
away. gglib's own CLI and GUI read the key from settings and carry on; a
hand-configured local client will start getting `401` and needs the key added
once. `enable` says so every time it switches remote access on; one answered
by a session that was already up, or that the daemon put back while it
waited, switched nothing on and says that instead.

**Turning it back off on a loopback proxy: unset, then rebind — in that
order.** `enable` says authentication never turns off by itself, and it does
not, but there is a supported way to turn it off by hand. It works on a proxy
that binds loopback, which is the default and what `enable` assumes. A proxy
bound anywhere else is covered two paragraphs down, and this procedure does
not do what it looks like there:

```
gglib config unset proxy-api-key
gglib proxy stop        # then start it again on loopback — the default host
```

`gglib config set proxy-api-key ""` is *not* it; a blank would read
as "authentication is on" while accepting `Bearer ` from anyone, so it is
refused with `Proxy API key cannot be blank — clear it instead to disable
authentication`. In the desktop app, the API key's Clear under
Settings › Endpoint does what `unset` does; its Replace writes nothing while
the box is empty, so the key is kept.

The order is the part that surprises people, because it is the opposite of the
intuition. What matters is the proxy *rebinding*: the token it demands is
settled when the listener binds, so a listener that is already up has to go
down and come back. Unsetting alone reopens the proxy only while the listener
that `enable` closed is still up — that one bound on loopback before the key
existed, so it has no bind-time token to fall back on. Once a proxy has
*bound* with the key in settings, that key becomes its floor and unsetting no
longer opens anything. So unset first and rebind second. Rebind first and the
unset does nothing, which reads as the command having failed when it has not.
`gglib daemon stop` takes the proxy down with everything else and works the
same way.

**Off loopback the same two commands mint a new key instead of removing one.**
If the proxy you are restarting binds a non-loopback host — `gglib proxy --host
0.0.0.0`, a LAN address, a hostname — the rebind does not reopen it. It takes a
different branch: `resolve_api_key`
(`crates/gglib-runtime/src/proxy/api_key.rs`) finds no `--api-key`, finds
nothing stored because you have just cleared it, sees a host that is not
loopback, and *generates* a key rather than binding open — an endpoint on a
network gets a token whether or not anyone asked for one. It then writes that
key back into `proxy_api_key`, so the setting you cleared is populated again,
with a value you have never seen. The proxy comes back closed, your existing
clients start getting `401`, and the `unset` reads as having done nothing.

Read the new key with `gglib config reveal proxy-api-key`, which
prints it alone on stdout (`config show` says only that one is set). Then
either hand it to the clients, or set one you choose with `gglib config
set proxy-api-key <key>`.

There is no supported way to run an unauthenticated non-loopback proxy, and
that is the point rather than an accident of this procedure: the only path
that returns no token at all is the loopback one. If the endpoint must be
open, bind it to loopback and put whatever you trust — an SSH tunnel, a
reverse proxy — in front of it.

Back on loopback, two things do not come back with the reopening. A tunnel
that is still running keeps demanding each device's own key, which clearing
`proxy_api_key` does not touch — so this opens the local door only;
`gglib remote disable`
closes the remote one. And `/mcp` *does* come back open, along with `/v1/*`,
because it sits behind the same bearer guard. That is the ordinary posture of
a loopback proxy that never enabled remote access, not a new hole, but it is
worth knowing before you unset on a machine with a shell MCP server
configured. [ADR 0012](adr/0012-the-remote-tunnel.md), decision 2, has the
mechanism.

With remote access switched on, the `gglib proxy stop` in that procedure also
takes the tunnel down, and starting the proxy again does not bring it back,
as a proxy restart otherwise would. The proxy has come back demanding no key
with none stored, so putting the tunnel back would mean minting one, which
would lock the local proxy you have just opened, with nothing to tell you. The
daemon leaves the tunnel down instead, with the switch still on, and says so
in its log. `gglib remote enable` brings it back with a new key, which locks
the local proxy again; `gglib remote disable` switches remote access off.

**The proxy, and only the proxy.** The daemon's management API on
`127.0.0.1:9887` — the door `gglib`'s own commands and the desktop app come
through — is not affected. The daemon listens on loopback only and asks its
own token and no key, whatever `proxy_api_key` says. Enabling remote access
cannot lock you out of the tool you enabled it with.

**What the network learns.** By default the desktop publishes its address to
n0's discovery service so the ticket keeps working when it changes network,
and does *not* ask the router to open a port (UPnP/NAT-PMP is off on both
sides). `--no-discovery` removes the discovery contact at the cost of
mobility; `--relay` removes the public relays. What remains — a relay
knowing that two machines talk and how much — is observability, not
readability.

## What the other machine can reach

Everything the desktop's proxy serves — `/v1/models` and one entry of it at
`/v1/models/{name}`, a model's detail at
`/v1/gglib/models/{name}/detail`, `POST /v1/gglib/models/{name}/load`,
`/v1/chat/completions`, a press that ends a reply's thinking at `POST /v1/chat/completions/control`, `POST /v1/gglib/titles`, `POST /v1/embeddings`, `POST /v1/images/generations`, `GET /v1/gglib/images/drawing`, `/v1/gglib/runs`, `/v1/gglib/chats`, `POST /v1/gglib/chats/{id}/changes`, `POST /v1/gglib/chats/{id}/pictures`, `/v1/gglib/attachments`, the dashboard, `POST /v1/gglib/proxy/cache/clear`, `POST /v1/gglib/proxy/shutdown` —
with one exception. gglib's own routes are all under `/v1/gglib/`; the rest
of `/v1` is OpenAI's. Every refusal gglib writes there is OpenAI's error
object with a code from [error-codes.json](error-codes.json); a path the desktop does not
serve is `404 unknown_route`. `/mcp`, the tool gateway, is refused to every request
through the tunnel, whatever `enable` was given, because it starts any MCP
server configured on the desktop and a leaked key with a shell server
configured there is remote code execution. The refusal is a `403`
`mcp_not_allowed_over_tunnel`; local clients are unaffected. A device reaches
the servers open to it (`gglib mcp allow-remote`) through its runs instead
(below). The proxy tells a
tunnelled request apart by a marker the tunnel edge sets and a peer cannot
remove. Forging it denies yourself `/mcp`, and on `/v1/gglib/runs`, where a device
sees the runs it started and every run on the desktop's chats, and `/v1/gglib/chats`,
it lets a client that reaches the desktop's proxy directly act as that device:
this machine not reading a device's reply is a courtesy of the API, not a
boundary.

A paired device may draw with the desktop's image model at
`POST /v1/images/generations`, OpenAI's Images API: `{prompt, model?, n?,
size?, seed?}` answered with `{created, data: [{b64_json}], output_format}`.
gglib's own `image` (a base64 PNG) draws from that picture at its size, at
`strength` (0.05 to 1, 0.6 when absent), and with `mask` (a base64 PNG the
picture's size) only where the mask is white; the body may be 32 MiB.
That synchronous form carries no progress, and a render takes minutes; with
`"stream": true` the answer is server-sent events, gglib's
`image_generation.progress` at every stage and step, OpenAI's
`image_generation.partial_image` up to `partial_images` times (0 to 3; a
small preview frame, whose `size` is the size asked for, not its own), and
one `image_generation.completed` per image, which also names the image
model that drew it in gglib's own `model` key. Drawing uses the desktop and
changes nothing on it, like a chat. `GET /v1/gglib/images/drawing` answers whether
the desktop can draw, `{available, code?, reason?, model?, model_id?, models}`,
with the reason when it cannot (no image runtime, no image model, several
and no default). That answer is always a 200: its `code`,
`drawing_unavailable`, is the code a request to draw would be refused with,
not an error of the question; a device asks it before offering a Draw
button, and a desktop too old to have the route answers 404, which means it
cannot.

The proxy's answer also says which MCP servers a device's runs are offered:
`mcp_servers`, each server open to paired devices while a session is live,
as `{"id": 3, "name": "tavily"}`, read at each ask, `[]` when none is open,
and there whether or not the desktop can draw (a desktop with no image model
can still search). The list is in order of name and then id, and two servers
that share a name are each listed, with their own ids: a device tells them
apart by id, which a rename keeps and a server deleted and added again does
not. A device that reads a server there sends each question with the ids
of the servers the person picked for that chat in `tools`, `tools=3,7`
(below); a chat that picked none, or turned its tools off, sends a plain
chat run, or `tools=none` when the person draws. A desktop from before the
list sends no such key, and a device sends it nothing new.
The daemon's own `GET /api/images/drawing` does not carry it.

`models` lists the desktop's image models, so a device can let a person pick
one: `{id, name, family, complete, missing, default, resident}` each, by
family and then by name. `complete` is false for a model with no file for a
role its family needs, and `missing` names those roles; such a model cannot
be chosen. `default` marks the one a request that names no model draws with,
on at most one row. `resident` is true for one loaded now: choosing
another means a load before the picture starts. The list is
there also when `available` is false, and is empty when the desktop has no
image runtime. A desktop from before the list sends no `models` key, and a
device offers no choice there. A device already reads each image model's
name and id from `/v1/models`; this adds its family, whether its files are
complete and which roles are not, which is the default and which is loaded.
No path is sent, and nothing about a model that chats.

`GET /v1/gglib/images/drawing?image_model=<id>` asks about one of those models, by
its `id`: the answer is whether a message drawn with it would be accepted,
`model` and `model_id` naming it when so. When not, `code` is the code such
a request is refused with: `model_not_found` for a model no longer there,
`not_an_image_model`, or `image_model_incomplete` with the missing roles in
the reason. A chosen model is never swapped for the default.

A paired device may read the desktop's chats at `/v1/gglib/chats` and carry one on
with `PUT /v1/gglib/runs/{id}?kind=agent` and `{conversation_id, content, images?, thinking?, draw?, image_model?}`: the
desktop runs the reply from its own record and saves both rows, marked with
the device's name, and its own page and every paired device can follow that
run. A chat that stored its model runs on that model by its id, the one its
last turn on the desktop used, so another of the same name cannot answer it;
one that ran on the machine the desktop is itself paired with is refused,
`409 conflict`, in a sentence that does not name that machine, and its model
is never looked up as a name in the desktop's catalogue. Nothing is copied to the device, only a named device
gets past `403 device_not_named`, and `gglib remote forget` takes the chats
away with the key, though a reply the device already started still finishes
and is saved. Such a turn is offered the tools of the MCP servers the
desktop has open to paired devices, each by its qualified `{id}:{tool}` name: all
of them when the chat's settings name no tool, only those its list names
when it names some, by that name or the tool's bare one, and none when its
tools are off; never a tool no open server has, never every tool, and
never gglib's own file tools. An open server that is not running is started
when the run starts, after its model is ready, and one that is disabled,
invalid, or fails to start is left out, with a warning in the desktop's log
that names it and why (for one that failed to start, what it printed on stderr, as the
desktop's own start warning does; never a tool's arguments or results), and the reply
runs without it. The grant is the server's own flag, read when each run
starts: a server renamed keeps it, and one deleted and added again under the
same name starts closed. A saved reply's row says how it was made in its
`metadata`: beside its token counts, the context its model was launched with
(`contextSize`), how many earlier messages the run left out to fit
(`trimmedMessages`) and why the model stopped (`finishReason`), each only
when it is known, so a device that opens the chat reads them with no route
of their own ([Context reading](clients.md#context-reading)).

The `PUT` answers as soon as the run is made, before the chat's model is
loaded. A model that has to load shows as a `waiting` event in the run,
whose `said` is the sentence to show for it ("Loading Qwen3-4B… 12 s"),
worded by the daemon so every client says the same; a frame from an older
daemon has none. While every agent-loop slot is taken, the run first waits
in line for one, as a phone-kept chat run does (below). A model that cannot be loaded ends the run
`failed` with `model_unavailable` rather than refusing the `PUT`, or with
`model_not_found`, naming it, when the hub does not hold it; a client
shows a run's error code as it would the `PUT`'s. Such a run has written
nothing to the chat. A request the model's server refused ends the run with
the refusal's code when it is gglib's own (`model_cannot_read_images`, say),
else `agent_error`; on a paired machine's model the `error` event's
sentence names that machine (`LLM stream error: <machine> answered …`).

A turn sent with the device's Draw button pressed says `"draw": true`, and
only then is the desktop's chat model offered its image tool, for that one
message: it writes the prompt, draws with the desktop's image model, and the
picture is saved on the reply's tool row. Whether to draw is not left to the
model: the reply's first step must be the call for the picture, and a model
that answers in words instead, or calls only some other tool, ends the run
`failed`, `image_generation_failed`, "the model did not ask for the picture;
try again or pick a model that calls tools". The picture is asked for once:
after the tool has run the model is offered no tools, and what it then says
is the reply's text ("The model said nothing after the drawing tool ran."
when it says nothing). For those words the desktop tells the model, in an
instruction no transcript holds, to say in a sentence or two what it asked
the tool to draw, or what went wrong. This needs no MCP server open, since
the image tool is not one, and it holds for a chat with its
tools turned off: the button is the person's choice for that message. A turn without the
key is offered no image tool. A desktop that cannot draw refuses the turn,
`400 drawing_unavailable`, with the reason; a device asks
`GET /v1/gglib/images/drawing` first, and never sends the key to a desktop that
answers 404 there, which would refuse a body with a key it does not know.
Cancelling the run while the picture is drawn (`POST
/v1/gglib/runs/{id}/cancel`, a device's Stop) stops the render on the desktop:
`sd-server` ends the job at the end of the step it is drawing, the chats
that waited behind the render go on then, and the image model stays loaded
for the next picture. A job that has not ended after fifteen seconds has
its `sd-server` stopped, and the next picture loads the model again. The
run ends `cancelled`, as any cancelled run does.

On the turns after a picture, a chat model that reads images is shown the
most recent one: the desktop sends it with the message that followed it,
from its own rows, on every later turn of that chat. A device sends nothing
for this, and a turn is never refused `model_cannot_read_images` for a
picture a tool made; a model with no projector reads the chat without it
([Images](clients.md#images)). Seeing the picture does not let the model
draw: a turn without `"draw": true` is still offered no image tool.

A device that has drawn a picture again from one a tool drew, fixed or
redone, keeps the result beside it with `POST /v1/gglib/chats/{id}/pictures` and
`{"from": <id>, "image": <id>}`. Both are ids of images the desktop holds:
`from` is the picture it was made from, and `image` is the newer one, sent
first to `POST /v1/gglib/attachments`. The desktop links `image` to the latest
tool row of the chat that carries `from`, after the images that row has, in
place and on no branch, and answers `200` with that row's images, oldest
first, each `{id, mime, width, height}`, the kept one last. A picture the
row already carries is not linked twice: the row is answered as it was,
with that picture where it already sat. When the row is the chat's most
recent that drew, its last image is the one a chat model that reads images
is shown; a picture kept on an older reply's row is not. A chat that is not
there is
`404 not_found`. A `from` no tool row of the chat carries, or an `image`
the desktop does not hold, is `400 attachment_not_found`. A body that is
not those two ids, one with any other key included, is `400
invalid_request`. A refusal writes nothing. The route is for a named device
only, as `/v1/gglib/chats` is. A desktop whose gglib predates it answers 404 with
no `code`. This machine's daemon does not relay it to a paired machine:
there is no `/api/remote` route for it.

A turn that draws may also say which of the desktop's image models draws
it: `"image_model": <id>`, the `id` of a row in `GET /v1/gglib/images/drawing`'s
`models`. It goes with `"draw": true`; a turn that says it without is
`400 invalid_request`. Left out, the desktop's default rule draws (its
default image model, else the only complete one). A chosen model that is no
longer there, is not an image model or lacks a file refuses the turn, `400`
with `model_not_found`, `not_an_image_model` or `image_model_incomplete` and
the sentence that says why, before anything is written or loaded; it is
never swapped for the default. The desktop remembers nothing of the choice:
a device that keeps one says it on every turn that draws, and asks
`GET /v1/gglib/images/drawing?image_model=<id>` to show whether it still holds.
The chat model is not told of it and cannot fill it. A device sends the key
only to a desktop whose availability answer carried `models`: an older one
refuses a body with a key it does not know.

A run's events are read at `GET /v1/gglib/runs/{id}/events?after=<n>` as
server-sent events, from the one after the `id` a client last read. Each
logged event is an `id: <seq>` and its `data:`. Beside the log come two
events with no `id`, which a reconnect cursor never counts: they are never
logged, only the newest is kept, and a client that reconnects is sent the
current one once. `event: preview` is the picture a drawing tool is making,
`{"tool_call_id", "frame": {"mime", "step", "total", "b64"}}`, gone once that
call's `tool_call_complete` comes. `event: thinking` is what the model is
thinking, in one line, while it thinks: `{"line": "…"}`, the opening sentence
of its newest paragraph, at most one new line every four seconds
([`contracts/runs/thinking_stream.txt`](../contracts/runs/thinking_stream.txt)
on an agent run,
[`thinking_stream_chat.txt`](../contracts/runs/thinking_stream_chat.txt) on
a plain chat run).
It comes on both kinds of run and needs nothing in the request. A client
drops its line on the frame that starts answer text or a tool call, and at
the run's end; no event says it is over. On a run whose frames are the agent
loop's, that frame is a `text_delta` with text, a `tool_call_writing` or a
`tool_call_start`; on one whose frames are OpenAI chunks, a chunk whose
delta has `content` with text or `tool_calls`. A role chunk, a progress
chunk or an empty `content` ends nothing. The line is display only: the
desktop decides nothing from it, and it is in no saved row. The run's end is
one `event: run` with the run's final state, and the stream closes after it.
A client passes over an event name it does not know.

A person can wrap up a run's thinking without ending its reply: the model
stops thinking and goes on, to its answer or a tool call. It ends that
step's thinking only, and is not cancel: the run goes on and ends as it
would. `POST /v1/gglib/runs/{id}/wrap-up` asks a device's own run, and a run
on a hub chat, as `…/cancel` does, refused as cancel is; this machine asks
its runs at `POST /api/runs/{id}/wrap-up`, and a far run through the daemon at
`POST /api/remote/runs/{run_id}/wrap-up`, which a paired machine whose gglib
does not list the `wrap_up` feature on its `/v1/models` refuses in fixed
words (`409`, "…, on gglib <version>, cannot wrap up a run's thinking for
this machine; update gglib there"). Each answers the run as it stands. While
a stretch of the model's thinking is live (thinking text has arrived and no
frame that starts answer text or a tool call since), the run sends one press,
through the door its turns go through, naming the reply's completion id;
asked at any other time, of a stretch already pressed, or of a run that has
ended, it sends nothing. A press llama-server took logs one event in the
run's log, `{"type":"thinking_wrapped_up"}`, numbered like any other and the
same on both kinds of run, among a plain chat run's chunks too
([`contracts/runs/thinking_wrapped_up.txt`](../contracts/runs/thinking_wrapped_up.txt),
[`thinking_wrapped_up_chat.txt`](../contracts/runs/thinking_wrapped_up_chat.txt)).
The reply the desktop saves says so on that turn's assistant row
(`"thinkingWrappedUp": true` in its metadata), and the press is one line in
the endpoint's log and one in the model's `thinking_wrapped_up` count on the
dashboard. A press for a run whose model is on a paired machine is one line
and one count on that machine's endpoint, and one of each on this machine
too, under the name that machine has for the model, in the ledger such a
run's loop guard trips are counted in. A run's info says beforehand whether a
press can work on it at
all: `"can_wrap_up": true`, left out when false, and read as false where it
is left out, as an older gglib leaves it out. It is fixed when the run is
made, and does not say whether the model is thinking now. A client that
finds a run already live on opening a chat, rather than starting it, reads
`can_wrap_up` from that run's entry in `GET /v1/gglib/runs`, which lists a
run on a hub chat to every device. A client offers
its button only on a run whose info says `can_wrap_up`, while the run's
stream says the model thinks: it shows the button on a `reasoning_delta`
(on a chat run, a chunk whose delta has `reasoning_content`) and withdraws it
on the frame that drops the thinking line and at the run's end. The button
follows the stream: the answer to a press shows or hides nothing.

The press itself is a route of the endpoint's, at llama-server's own path:
`POST /v1/chat/completions/control` with `{"id": <the reply's completion id,
the top-level id of its chunks>, "action": "reasoning_end", "model":
<the model, as a chat request names it>}`, behind the endpoint's key and on
the tunnel's list. The endpoint finds that model among the servers running
now, never loading or admitting one, so a press waits behind no reply, and
hands its llama-server `{"id", "action"}` alone. llama-server's answer comes
back as it came: `200 {"success": true}` when the reply was live and armed
(gglib's own turns carry `"reasoning_control": true`; a client's own request
is left as it sent it), `200 {"success": false, "message": "no active
completion for this id"}` once the reply has ended, and `200 {"success":
false, "message": "reasoning control not enabled for this completion"}` for
a reply sent without the key. `{"success": true}` says the press was taken,
not that thinking was cut short: a reply already writing its answer takes
it and changes nothing. Refused, and nothing sent: a body that is not a
press (`400 invalid_request`), a model not running here (`409
model_not_running`), and a model gglib's own in-process engine serves (`409
cannot_wrap_up`). A server that cannot be reached, breaks off its answer or
answers what is not JSON is `502 upstream_error`; by then the press may have
reached it. Each is recorded as another client copies it in
[`contracts/proxy/control.json`](../contracts/proxy/control.json).

A chat the device keeps itself is named at `POST /v1/gglib/titles` with
`{"model": <the model, as a chat request names it>, "questions": [<text>]}`,
the chat's questions from its first, of which two are read. The desktop asks
the model for a few words and answers `200 {"title": "…"}`, or `200 {"title":
null}` when the reply was no title, or when the questions hold too little to
name, which no model is asked about. It is a chat completion in all else: it
waits its turn, loads the model if it has to, and is refused as one is. A body
with any other key is `400 invalid_request`. The desktop keeps nothing of it.
The request, what llama-server is sent and each answer are recorded in
[`contracts/proxy/titles.json`](../contracts/proxy/titles.json).

A chat the device keeps itself can use the desktop's tools and draw too.
`PUT /v1/gglib/runs/{id}?kind=chat&tools=3,7` takes the device's unchanged OpenAI
chat request, whole history included, and runs it through the desktop's
agent loop on the model it names, offered the tools of the servers it names
by id, of those the desktop has open to paired devices (the ids in the
drawing answer's `mcp_servers`). With `&draw=true` it is also offered the
image tool for that message, whose first step must be the call for the
picture as on a desktop chat, whichever servers it names. `tools=none`
names no server: the run is offered none of those servers' tools and starts
none of them, so `draw=true` offers the image tool alone, and without it the
run calls no tool. `tools` is `none` or ids in canonical decimal joined by
commas, `7,3,7` read as `{3, 7}`; anything else is `400 invalid_request`: an
empty value, an empty id (`3,,7`), `0`, a sign, a leading zero, `none`
beside an id, the key twice, and any word, `builtin` among them; no value
names every open server. A desktop that does not know a value so refuses it
rather than running tools the device keeps out. An id that is well formed
but not open, closed since the device last asked or never a server's, is
dropped when the run starts, never started and never refused: the run gets
the named servers that are open, and the image tool with Draw, and the
desktop's log has one warning naming the ids it dropped. A `PUT` under the
id of a run already started answers with that run, and the run keeps the
servers it started with whatever the query names now
([ADR 0026](adr/0026-a-paired-devices-chat-run-names-the-open-servers-it-may-use-by-id.md)). The chosen
image model goes in the query beside it, `&image_model=<id>`, with the same
rules and refusals as a turn's; `image_model` without `tools`, or
beside `kind=agent`, is `400 invalid_request`, and so is `tools` beside
`kind=agent`, whose turn takes its tools from the chat's settings. Images
sent inline as data URLs are stored on the desktop for the run and removed
at the first daemon start a day or more later, since no chat there links
them. Nothing is saved to any
chat on the desktop: the device keeps the conversation and reads the reply
from the run. That run's listing says `"frames": "agent"`: its events are
the agent loop's (`tool_progress`, `waiting`, `tool_call_writing` while the
model writes a call, `tool_call_complete` with its images), not OpenAI chunks, and a run without the key is read as OpenAI's.
A `tool_call_start` frame for an MCP server's tool names that server,
`"server": "Tavily Web Search"`; one for gglib's own tool has no `server`
key.
The request's sampling is not read, its `max_tokens` included; the desktop's
settings for the model apply, as on a turn. Where they name no `max_tokens`,
each of the model's turns in the run is limited to 16384 tokens (32768 for
a `reasoning`-tagged model), or to a thinking budget the settings name plus
8192 when that is more, so a turn the model never ends stops there rather
than at the end of the context; the device's `max_tokens` neither raises nor
lowers it. A run on a paired machine's model is not limited from this side:
no `max_tokens` is sent, and that machine's own settings for the model
apply there. Its Thinking choice is read: a
body with `"reasoning_budget_tokens": 0`, which is how a device turns thinking
off for a chat it keeps ([Thinking](clients.md#thinking)), runs with a thinking
budget of `0`, and any other budget is sampling and is not read. The run is
the desktop's agent loop, so its iteration, loop-detection and stagnation
limits apply, where a plain chat run honoured the body. A reply the model's
server cut off at its token limit while it wrote a call, or before it wrote
any text, ends the run `failed`, `turn_too_long`, after an `error` event
that says the turn ran too long, and the call is not run, unless it was the
words after a drawn picture, which keep the picture; a reply cut off
in its text is taken as if it had stopped, after a `system_warning` that
says it was cut off ([Context reading](clients.md#context-reading)). A final
reply with no text, or one that starts with a tool call written as text when
the run offered no tools, ends the run `failed`, `no_answer`, after an
`error` event that says the model gave no answer; what the model wrote, its
thinking included, is in the events before it. The open servers'
tools are offered to whatever model the request names: the model list says
nothing yet of which models call tools, so a model that cannot is offered
them anyway and may answer oddly. Every such run takes one of the
desktop's four agent-loop slots, which a device's runs share with the
desktop page's chats and runs, those that draw included. While four run at once, a
device's run, this one or a turn on a hub chat, waits in line for a slot:
the `PUT` answers at once, and the run, still `queued`, says so each second
as a `waiting` event with `"reason": "agent_slot"`, its `position` (1 is
next) and a `said` such as "Waiting for a free agent slot, 2 in line… 5 s".
The line is first come, first served: a slot that frees goes to the run at
its head. Up to 16 runs wait; one more is refused `429 agent_busy` at once,
and a run that waits two minutes ends `failed`, `agent_busy`, having
written nothing. A run leaves the line when it is cancelled, when its
device is forgotten (a phone-kept chat run only; a turn on a hub chat is
the chat's and carries on), or when the desktop stops. A run outlives its
reader, so a client that stops reading does not give up its place. The
desktop page's own turn is still refused `429 agent_busy` at once while
every slot is taken. Without `tools` a chat run is recorded exactly
as before.

Such a turn may also say the chat's Thinking choice, `"thinking": "off"` or
`"thinking": "default"`, and says it only when the user changes it. `off`
runs that turn with a thinking budget of `0`, and the desktop remembers it on
the chat, so every later turn there runs the same way, whichever device or
page sends it; `default` forgets it; a turn that says neither runs as the
chat remembers. An opened chat says what it remembers in its `settings`:
`"thinking": "off"`, or no such key. The choice is written when the turn's
run starts, so a turn that is refused, or that repeats a run's id, changes
nothing. No route was added for it, and it is the only setting of a chat a
turn sets by its body. Which models think is in the model list
([Thinking](clients.md#thinking)). A desktop whose gglib predates the key
refuses a turn that carries it, `400 invalid_request`, as it would any key it
does not know; it lists no model as one that thinks either, so a client that
offers the choice only for those models never sends it there.

Such a turn may carry images, and they cross the tunnel by reference. The
device sends each file once, as the raw body of `POST /v1/gglib/attachments`: a PNG
or a JPEG by its first bytes, at most 8 MiB, else `413 image_too_large` or
`400 unsupported_image`. The desktop stores the bytes exactly as they came,
under their SHA-256, and answers that id with the image's type, its size in
pixels and the prompt tokens it is estimated to cost; the same bytes sent
twice are one image and the same answer. The turn then names its images,
`{conversation_id, content, images}`, and needs text or an image. An id the
desktop does not hold is `400 attachment_not_found`, a chat whose images,
the turn's and the history's, are over 16 MiB together is `400
request_images_too_large`, and a chat whose model has no projector is `400
model_cannot_read_images`; each is answered before the model is loaded or a
row is saved. So what crosses is the file, once;
after that a turn is its text and ids, and an opened chat lists each row's
images by id, type and size, with no bytes. A device reads the bytes of one
with `GET /v1/gglib/attachments/{id}`, which answers them as they were sent, with
`no-store`, so the device keeps no image, as it keeps no chat. Both routes
are for a named device only, as `/v1/gglib/chats` is. An image no message names,
last uploaded more than a day ago, is deleted when the desktop's daemon next
starts, so one uploaded for a turn that was never sent does not stay; one a
message names stays as long as the message does.

On the joined machine the same two routes are behind its own daemon, at
`POST /api/remote/attachments` and `GET /api/remote/attachments/{id}`, which
adds the key as it does for the desktop's chats and keeps nothing. What it
reads back it serves as `image/png` or `image/jpeg` when the desktop said
so, and otherwise as `application/octet-stream`, with `nosniff` and
`no-store`. The chat
page uses both for a far chat: an image pasted, dropped or picked there is
uploaded to the desktop's store as it is added, the turn names it by the id
the desktop answered, and a turn's image is shown by reading it back through
this route.

The model list carries each model's id in the desktop's catalog
(`gglib_id`), the desktop's name (`machine_name`, its host name's first
label), and which gglib it runs: `gglib`, its `version` and the `features`
it serves (`chats`, `runs`, `drawing`, `status`, `wrap_up`, `titles`). The laptop reads it on each
connect, and before each of gglib's own calls unless what it read then
already serves that call. A desktop whose list has no `gglib` object runs a
gglib from before devices said their version: each of those calls is refused
with a sentence asking for it to be updated. One that does not list a
feature has the calls that need it refused, saying so. A laptop or phone on a
gglib from before its own routes moved under `/v1/gglib/` still reaches an
updated desktop's OpenAI routes, but every one of gglib's own calls gets a
404: update the devices along with it.

A model's detail is what the desktop's own inspector shows, minus the
paths of the file and its projector on the desktop's disk and the port it
serves on; whether the model reads images is sent (`imageInput`). Reading
either changes nothing on the desktop, and `/health`, open to anyone who can
reach the port, carries neither.

A tunnelled request the edge did not admit on a *device* key reaches no
protected route: `403 device_not_paired`, before the `/mcp` refusal is reached. The
edge forwards nothing else today, so this is a second lock on the same door: a
pairing code is answered by the edge itself and refused as a key anywhere
else. Local clients are unaffected — they carry no marker.

## Why the port does not inject the key

The laptop's port could add `Authorization` to every request passing
through it, and then any client on the laptop would work without
configuration. It does not, on purpose: that would make every process on
the laptop an authenticated client of the desktop, which is a larger grant
than the one you made when you paired. gglib's own commands attach the key
because you asked them to; a third-party client supplies it as its API key,
which is the ordinary OpenAI-compatible arrangement, and
`gglib config reveal remote-pairing.api-key` prints it for that
client. The key in question is
this device's own, which is also what bounds the mistake: a key that leaks
here is one the desktop can retire on its own.

## Troubleshooting

| You see | It means |
|---------|----------|
| `the remote machine did not answer within 30 seconds`, or 25 when pairing | The desktop is off, offline, or has had its endpoint key deleted since. `join` binds the local port before it has reached anything, so this is the wait for first contact timing out rather than the dial failing. The ticket itself does not go stale on a restart any more; if the desktop is simply asleep, the port is released; run `gglib remote join` again once it is awake. |
| `the tunnel closed before the remote machine answered` | The local end went away while the dial was still looking. Nothing was sent through it, so the pairing code is unspent — try `gglib remote join` again with the same string. |
| `Connected: … — away 3m` in `gglib remote status` | The desktop has not answered for that long. The port here is still bound and still dialling; nothing to do but wait for the desktop, or wake it. |
| `Port 8180 was taken by something else, so this is on … instead` | The port the pairing was last reachable on is in use. The new one is remembered; point any client at it, or free the old port and `--port 8180` to pin it back. |
| `the far machine refused the pairing code` | The code was mistyped, has expired (two minutes), or was used already. A mistyped code costs only that attempt: check it and run `gglib remote join` again while the code is still on screen. Once it has gone, run `gglib remote invite` on the desktop for a new one. |
| `this machine holds no key for that remote` | You gave a bare ticket but never paired with this desktop. Use the full `<ticket>-<code>` string once. |
| `could not use the key this machine joins that remote with` | The laptop's endpoint key for that desktop, whose path the message names, is not a key, can be read by other accounts, or is not a regular file; the message gives the reason. It was not replaced. Do what the reason says — `chmod 600` a key others can read — or delete the file and run `gglib remote join` again: a new key is minted, and the desktop sees this laptop as a new endpoint. |
| `could not make the key this machine joins that remote with` | The laptop had no key for that desktop, and could not write its first one at the path the message names: a full disk, a folder this user cannot write to, or a filesystem with no hard links, for example; the message gives the reason. There is no file to delete. Fix what the reason names and run `gglib remote join` again. |
| `could not make …, where the key this machine joins with is kept` | The folder for the laptop's endpoint keys, which the message names, could not be made: a file is in its way, or this user cannot create a folder there. Move the file aside or fix the permissions, and run `gglib remote join` again. |
| `<name> is not admitting this device's key` | That machine is not admitting this device's key. Either it has retired this device, or you dialled a bare ticket for a machine this laptop never paired with. A rotation is *not* a cause any more. Invite this device again on the desktop and redeem the fresh `<ticket>-<code>`. |
| `connected to a machine this one holds no key for` | The laptop is connected to a desktop whose key it does not hold: the stored pairing is another machine's, or there is none. Every request through the tunnel, `gglib daemon stop --remote` included, is refused here before anything is sent, so another machine's key never reaches this one. Run `gglib remote invite` on the desktop and `gglib remote join` with the full `<ticket>-<code>` string. |
| `<name> runs a gglib older than this machine's <version> — update gglib on <name>` | The desktop's model list does not say which gglib it runs, so it is from before devices said their version. Its models, chats and runs, whether it can draw, and `gglib daemon stop --remote` are refused from here until it is updated; there is no fallback. A render (`/v1/images/generations`, an OpenAI route) is still sent. Update gglib on the desktop. |
| `<name>, on gglib <version>, does not share its chats with this machine` (or runs, or does not draw) | The desktop runs a current gglib, but the process answering does not serve that feature. |
| `no model 7 here; desk's models need --remote (gglib model list --remote)` | The laptop has no model with that id or name, and is paired. An id from `gglib model list --remote` is the desktop's: add `--remote`. |
| `looking up '7' on desk`, caused by a 404 | `chat`, `q` or `model inspect --remote` asked the desktop for a model it does not have. Nothing was sent as a turn. `gglib model list --remote` lists what it has. |
| `this chat ran on a machine this one is no longer paired with, so it cannot be resumed here` | `gglib chat --continue` on a chat that ran on a desktop the laptop has since replaced with another pairing. Its model is that desktop's; join it again to resume the chat, or start a new one. |
| `this chat ran on this machine and continues here; drop --remote to resume it` | `--continue` with `--remote` on a chat that ran on the laptop. Leave out `--remote`. |
| `403 device_not_paired` | The request reached the desktop's proxy marked as tunnelled but naming no device, which the tunnel edge never sends: markers forged by a client that reached the proxy directly. A pairing code used as an API key does not get this far; the edge refuses it like any key it does not hold. |
| `invalid or missing bearer token` | The same refusal, unrendered — what a third-party OpenAI client pointed at the loopback port sees, since gglib is not in that request's path to translate it. |
| `403 ORIGIN_NOT_ALLOWED` from `:9887`, or `origin_not_allowed` from the proxy | A page on another site asked to change something. A page of your own gets this behind a reverse proxy that rewrites `Host`: pass `Host` through, and name it with `--allowed-host`. A browser extension gets it from the proxy on every change: its `chrome-extension://` or `moz-extension://` origin is not a local page, and no setting admits one. |
| `this route needs the daemon's token` | The daemon was asked for something without its token, or with one from before its last start. Run the command from `gglib` on this machine, as the account that runs the daemon, or open the dashboard from the link `gglib web` prints again. |
| `403 mcp_not_allowed_over_tunnel` | `/mcp` is never reachable through the tunnel, and no flag opens it. A device's chats reach the MCP servers the desktop's `gglib mcp allow-remote <server>` opens to them, those each chat names by id, through their runs. |
| `400 invalid_request`, ``` `tools` is `none` or the ids of servers in `mcp_servers` joined by commas ``` | A device sent a run whose `tools` is neither `none` nor server ids joined by commas. An app that predates naming servers by id (ggchat 0.11.0 and older) mostly fails before this: it cannot read a drawing answer that lists a server, so it shows Draw as unknown and sends plain chat runs while any server is open. It sends `tools=builtin`, and gets this, only from an answer it read before the desktop was updated. Update the app on the device. |
| A local client on the desktop starts getting `401` | Enabling put the key on the local proxy (`:8080`; the daemon on `:9887` is unaffected). Add the key to that client; it stays on after `disable`. |
| `gglib remote enable` says it is already enabled | The switch is already on, and nothing needs re-running to keep it that way. To pair another device, `gglib remote invite` — it offers a code against the tunnel that is up rather than refusing. To change the flags it was enabled with, `disable` first; the ticket is the same one afterwards. |
| `remote access is already being enabled` | Another `enable` is arming the tunnel; a daemon that has just started is still putting its own back after the twenty seconds commands wait for it; or the daemon is putting the tunnel back after the proxy was started again, which commands do not wait for. `gglib remote status` shows when the ticket is up; run the command again then, or `gglib remote disable` to give up on it. |
| `disable` says `Daemon is not running` | No daemon was running, so `disable` switched remote access off in settings instead, and the next start will not put the tunnel back. `gglib remote enable` turns it on again. |
| A row in `gglib remote list` reads `key held, no record` | This machine holds a key under that id and the device list has no row for it, so the id is all that is known. Nothing should leave one. It is not put on the tunnel the next time the tunnel comes up, though a tunnel that is up now may still admit it until then. `gglib remote forget <id>` retires the key. |
| A row in `gglib remote list` reads `invited …, never joined` | A code was offered for that device and nobody redeemed it. The key was minted but never transmitted, so nobody holds it; `gglib remote forget <id>` tidies the row away. Unspent invites are listed rather than swept on a timer, so that what the machine issued is always visible. |

## Not yet

Pairing over the LAN without a ticket, and pinning the pairing request to a
specific peer, are noted in the ADR's
[out of scope](adr/0012-the-remote-tunnel.md#out-of-scope) section. A phone
client is out of scope for gglib too, but it is no longer missing:
[ggchat](https://github.com/mmogr/ggchat) is one, built as its own product.
