# Daemon Client

<!-- module-docs:start -->

The CLI's side of the daemon contract: probe, auto-launch, and typed calls
against the management API on `127.0.0.1:{daemon_port()}`.

[`ensure_daemon`] is the entry point every runtime-owning command goes
through: probe `/health` for the `gglib-daemon` identity marker; if nothing
answers, spawn `gglib daemon run` detached (own process group, output to
`<data_root>/logs/daemon.log`) and poll until it is up. A port held by
something that is *not* a gglib daemon is a hard error, never fought over.

[`running`] is the same probe for a command that only reports on the daemon,
stops something on it, or asks it what only a running one knows (whether it
is replying to the chat `gglib chat --continue` names): it hands back the
daemon when one is up, says what is there instead when none is, and never
launches one. Either way the [`DaemonHandle`] carries the daemon's token,
which [`auth::daemon_token`] reads, and every call made through it sends that
token, so no command reads or attaches one itself.

This module is responsible for finding or starting the daemon and for the
thin request wrappers commands share. It is **not** responsible for
rendering — handlers own their output — and it never falls back to
instantiating a local runtime: single process ownership is the point.

`library_changes.rs` keeps the events a command's `ModelOps` emit for what
it changes in the library and, when the command is over, posts them to the
daemon that serves that library, so an app open on it shows the change. It
asks [`running`] for the daemon only when this data root holds a daemon's
token, which is then the credential presented: a daemon that serves this
library left it there, and a key says nothing of which library a daemon
serves. A daemon that is not there, or does not take the event, fails
nothing.

`hub_limited.rs` sends a call again when the daemon answers that Hugging
Face's rate limit refused a Hub read it needed (429, type
`hub_rate_limited`): it waits the seconds the answer names, its status line
counting down, and sends it again, five times in all at most, so it waits
at most four times. The daemon does not hold a request while
the limit lasts, so a one-shot command's call waits here; the queue of
`gglib model download` goes through it. A 429 of any other type is the
call's own.

`upgrade.rs` holds the call that has the daemon bring a model up to date, and
`explain.rs` the one that asks it for a model's launch explained over the
models it has loaded, which `gglib model explain` prints while it runs.
`settings.rs` the one that sends it a download queue size a command
stored, through the settings route the app writes with.
`images.rs` is `ImageGenerator`, core's image generation port over the
daemon's `POST /api/images/generations` with `stream: true`, or over the
paired machine's `/v1/images/generations` through `FarProxy` for `gglib
image --remote`: progress events become reports, completed events images,
and an error event or a refused request the daemon's code and words;
whether it can draw is the daemon's `GET /api/images/drawing`, asked by
`/draw`. `runs.rs` holds the run calls, a turn put to one of this
machine's chats (`?kind=agent`, refused in the daemon's own words) among
them, and the change to a chat a turn answering it follows
(`/api/conversations/{id}/changes`), and reads a run's event stream, whose events `drain_items` turns into
numbered frames and the run's final state; a tool's preview, which carries
no number, is skipped. `sse.rs`
reads a stream of JSON events, such as a benchmark's. Neither cuts its stream
into events itself: `gglib_core::sse::DataFrames` does, for these two and for
`gglib proxy dashboard`.

<!-- module-docs:end -->
