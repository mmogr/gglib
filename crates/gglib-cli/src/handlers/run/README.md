# run

<!-- module-docs:start -->

`gglib run`: start a reply the daemon finishes, and read it later. A thin
client over `/api/runs/*`; the runs themselves live in the daemon, so closing
the terminal leaves the reply running.

# Module Layout

```text
run/
  mod.rs    — the subcommands, and routing them
  start.rs  — `start`: mint an id, start the run, print the id, or with
              `--follow` the reply as it arrives; `--image` puts each file in
              the request as a `data:` URL, checked first
  read.rs   — `list`, `show [--follow]`, `cancel`, `wrap-up`
  text.rs   — the reply text in a frame, from its content delta, and the
              mark a run logs when its thinking was wrapped up: what `show`
              writes of each frame, the reply to stdout and the mark's line
              to stderr
```

`show` without `--follow` prints the reply up to the event the run had
reached when asked, and says whether it is still going. A run a paired device
started is listed and can be cancelled here, but its reply is the device's.
`show` says on stderr where a person wrapped up the reply's thinking.

`wrap-up` asks a run to end its model's thinking: the model goes on to its
answer or a tool call, and the run is not cancelled. It is sent only while
the model thinks; a run whose model no press can reach is refused in fixed
words. `gglib chat` has no key for it; Ctrl+C there still cancels.

<!-- module-docs:end -->
