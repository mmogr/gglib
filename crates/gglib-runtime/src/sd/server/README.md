# server

<!-- module-docs:start -->

Running `sd-server` and drawing with it: its command line, its launch, and
the one driver every door draws through. The command line, readiness and
the drawing rules are in [the parent README](../README.md).

| File             | What it holds                                                           |
|------------------|-------------------------------------------------------------------------|
| `config.rs`      | `SdServerConfig`: the model, its family, its components and the port    |
| `args.rs`        | `sd-server`'s argv from the config and the family's recipe              |
| `spawn.rs`       | starting it, with piped output, as llama-server is started              |
| `capabilities.rs` | whether a ready sd-server can draw with its model, asked once at launch |
| `job.rs`         | `SdImageDriver`, the image generation port: admit, turn, submit, follow |
| `job_plan.rs`    | a request's model, size and count, refused before anything queues       |
| `source.rs`      | the picture a request draws from: read, sent, and pasted back around a mask |
| `job_api.rs`     | sd-server's async job API: submit, read a job, cancel                    |
| `job_poll.rs`    | following one job: stages, steps, decode, stall and deadline, and stopping one nobody reads |
| `fake_server.rs` | a test-only stand-in for `sd-server`: its model list, its capabilities and its job API |

<!-- module-docs:end -->
