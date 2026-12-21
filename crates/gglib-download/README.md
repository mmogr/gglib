# gglib-download

<!-- crate-header:start -->
![Tests](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-download-tests.json) ![Coverage](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-download-coverage.json) ![LOC](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-download-loc.json) ![Complexity](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-download-complexity.json)

Layer: **infrastructure** · [workspace diagram](../README.md#architecture-overview)
<!-- crate-header:end -->

Download queue and manager for `HuggingFace` model files.

Transfers run natively over HTTP, resumable and checksum-verified, with a
large file fetched as ranges at once, so downloads are fast with nothing to
set up.

## Architecture

This crate is in the **Infrastructure Layer** — it orchestrates downloads, asking the Hub through `gglib-core`'s `HfClientPort`.

## Internal Structure

```text
┌─────────────────────────────────────────────────────────────────────────────────────┐
│                             gglib-download                                          │
├─────────────────────────────────────────────────────────────────────────────────────┤
│                                                                                     │
│  ┌─────────────┐     ┌─────────────┐     ┌─────────────┐                            │
│  │   queue/    │ ◄── │  manager/   │ ──► │  executor/  │                            │
│  │  Task queue │     │  Public API │     │  Download   │                            │
│  │  & state    │     │  & facade   │     │  backends   │                            │
│  └─────────────┘     └─────────────┘     └─────────────┘                            │
│                                                                                     │
│  ┌─────────────┐                                                                    │
│  │  resolver/  │                                                                    │
│  │ Files and   │                                                                    │
│  │ shard logic │                                                                    │
│  └─────────────┘                                                                    │
│                                                                                     │
└─────────────────────────────────────────────────────────────────────────────────────┘
                                          │
                              depends on  │
                                          ▼
                                ┌───────────────────┐
                                │    gglib-core     │
                                │  (download types, │
                                │   HfClientPort)   │
                                └───────────────────┘
```

**Module Descriptions:**
- **`quant_selector.rs`** — Quantization selection logic for model downloads
- **`picked.rs`** — `download_pick`: the variant a download takes with none
  asked, listed and picked as the download does, for a listing to mark (★)
  before anything is fetched; asked apart from the listing, since its header
  reads take seconds
- **`queue/`** — The queue's state: what waits, in what order, and how the
  latest downloads ended
- **`resolver/`** — Which files a first download brings, and which an update
  of a model does
- **`executor/`** — The download transport: `native.rs` (`reqwest`) and the
  ranges it fetches a large file as
- **`manager/`** — High-level download manager facade

## Features

- **Queued Downloads** — One download runs at a time and the rest wait in the
  order they were queued. A waiting one can be moved or taken off. Queueing
  starts the runner, whether a repository is asked for (`queue_smart`) or a
  model's update (`queue_upgrade`).
- **One Way to Update** — A download of a variant the library has, and
  `gglib model upgrade`, are the same operation (`manager/update.rs`): the
  model is found by its files, fetched into the folder its download made and
  registered in its own row. One whose file was pointed elsewhere stays
  there when its weights are what the repository holds (`manager/beside.rs`),
  and is fetched into the models directory when not; nothing beside that file
  is touched. What matches is kept, whatever changed, is damaged or is
  missing is fetched, and what the new version has no more is deleted, unless
  a model uses it (`manager/landing.rs`). It is refused before a fetch when
  the disk has no room for what is still to come (`manager/room.rs`).
- **All Files or None** — Every file is staged beside its destination and
  verified before any is put in place. Then the old files are set aside, the
  new ones renamed in and the model registered, and a failure at any of those
  puts every old file back (`manager/swap.rs`).
- **One Row per Download** — The queue is served as one `QueueSnapshot`, on
  the REST route and the event stream alike: the running download, the waiting
  ones, and how the latest ended. A download is one row however many files it
  has, with its bytes over all of them, its phase (`Registering` between the
  last byte hitting disk and the model row being written), and its text
  ready to print. A snapshot is sent when the queue
  changes and four times a second while a file is fetched, each with the next
  `revision`.
- **Speed and ETA** — Computed once, by the download's meter, using
  `gglib_core::download::RateEstimator`, and carried on the row for every
  renderer to display verbatim. The speed is taken from the bytes received
  from the network and the time remaining from the bytes on disk (`meter.rs`):
  the ranges write to disk in large steps while a slow chunk holds the rest
  and the network runs flat, and a resumed or already-present file is bytes
  on disk that nobody received. Those took no time to arrive, so the time remaining counts them
  as done and leaves them out of its rate. One meter per *download*
  (`manager/meter.rs`), so the reported speed is continuous from its first
  file to its last. Renderers must
  not derive a rate from successive byte counts; `indicatif`'s built-in
  `{bytes_per_sec}` and `{eta}` are deliberately absent from every template
  here, because using them made the CLI and the GUI report different numbers
  for the same transfer. Both are `Option` on the wire and omitted when
  unknown — an absent rate is not a zero rate.
- **Automatic Model Registration** — Downloads are automatically registered in the database with parsed GGUF metadata.
  A weights file the GGUF reader refuses is registered all the same, without that
  metadata, and the download's completion message names the file and gives the
  reader's reason
- **One Revision** — A download is the snapshot it was resolved from: every
  file carries its repository, that repository's commit, its size and its
  SHA-256, and is fetched at that commit, so a repository that gains a
  commit between two shards still gives both at the first. An image model's
  companion is at its own repository's commit. The model is registered at
  the download's own commit, with the tags from the same answer: what a
  repository holds is asked once for a download.
- **Files Already on Disk** — A file at a download's destination is hashed in
  the worker, with `checking the … already on disk…` on its row. One that
  hashes to the listed SHA-256 is kept, and nothing is asked of the Hub for
  it. One of other bytes stays until its successor is put in place, so the
  disk needs room for both. An image model's component is kept while it is as
  the model's record has it, whatever its repository holds now. A file a model
  being served uses is neither replaced nor deleted: the manager asks before
  the fetch and again before anything is put in place (`ServedFilesPort`), and
  a refusal then keeps the verified parts for the next try.
- **Resume Support** — A native transfer cut off part-way leaves its part,
  `<file>.<first 16 hex digits of its SHA-256>.part`, and the next download
  of the same bytes asks only for what is missing, at any commit; every
  other part of that file is removed as a fetch starts, so a part of other
  bytes is never carried on from. A connection that sends nothing for 30 s is
  dropped and the transfer carries on over a new one, saying so on the row
  (`no data for 30s, reconnecting (1 of 3)…`); a connection that breaks or
  cannot be opened once bytes have arrived is reconnected the same way
  (`connection lost, reconnecting (1 of 3)…`). After three reconnects in a
  row with nothing arriving it gives up with a sentence that says trying
  again carries on from the part (or, with nothing downloaded, that nothing
  arrived). Any other failure is not retried: it ends as failed. Queued
  again, a download that was cut off carries on from its `.part`; one whose
  bytes failed their check starts over, its `.part` having been removed.
- **Shard Handling** — Automatic detection and download of sharded models
- **Projectors** — A download from a repository that has projectors fetches
  one with the model, as one more file of its group after the weights: the
  largest file whose header says it is a projector, whichever variant is
  downloaded (`download_group`), with its SHA-256. At completion the projector
  is handed to the registrar apart from the weights, and the model is linked
  to it when the file's header says it is a projector. A model keeps a link it
  has, unless that is to a projector an earlier download brought and this one
  brought its successor. A projector is never counted as a shard.
- **Image Companions** — An image model's download reads the first 1 MiB of
  its weights before anything is fetched; when the tensor names there are a
  family's, the family's companions (a VAE, text encoders) join the group
  after the weights and the projector, each fetched from its own repository
  into that repository's folder, so the download's total covers them and a
  second model of the family finds them on disk. At completion they are
  handed to the registrar apart and linked by the check a hand-made link
  passes. A companion is never counted as a shard, and an update never deletes
  one.
- **Native Downloads** — Every file is fetched with Rust `reqwest`: a resumable
  ranged GET whose bytes are hashed and checked against the SHA-256 the
  download was resolved with, written to the part, which is whole only once
  it checks out. An `X-Linked-Etag` naming other bytes refuses the
  transfer before a byte is taken. Needs nothing installed. The
  daemon and the CLI fetch a large file as 16 ranges at once, handed to the
  writer in order (`executor/ranges.rs`); the phone fetches over one
  connection. Each file has one count (`executor/progress.rs`): bytes on disk
  for the bar, and bytes off the network apart from them.
- **The Models Directory, Asked as a Download Starts** — A download goes
  under the models directory `gglib_core::paths::resolve_models_dir` answers
  as its first file starts (`manager/paths.rs`), and every file of it goes
  there. Unless its config names a directory, the manager keeps none from
  when it was built, so a daemon's next download goes where the directory
  resolves then: one stored while the daemon runs, unless the daemon's own
  environment names one.
- **Whole-Download Endings** — A download ends as a whole
  (`manager/ending.rs`). A file that fails, a cancel or a removal takes every
  file of the download off the queue, and the download leaves one outcome:
  completed, failed or cancelled. A cancel wins over a file that lands all
  the same: the model is not registered.
- **Bounded Drain on Cancel** — `cancel_all()` ends each waiting download as
  cancelled, tells the transfer in flight to stop, and
  then waits up to 5 s for in-flight jobs to finalize before returning,
  so callers (CLI, Tauri, Axum) don't exit while in-flight transfers are
  still cleaning up.

## Usage

```rust,ignore
use std::sync::Arc;
use gglib_download::{build_download_manager, DownloadManagerDeps, DownloadManagerPort};

// Build the manager with dependencies
let manager: Arc<dyn DownloadManagerPort> = Arc::new(build_download_manager(deps));

// Queue a download. It answers the download's ID, and starts the runner.
// - A named variant → looked up by its label
// - None named → the largest quantized variant that fits `budget`, the
//   load's budget (a GPU's memory, or with no GPU the share of RAM a
//   load spends), each counted with the projector fetched beside it; with
//   no budget, the smallest
let id = Arc::clone(&manager)
    .queue_smart("user/model".to_string(), None, budget)
    .await?;

// Monitor progress via events or poll status
let snapshot = manager.get_queue_snapshot().await?;
```

## Design Decisions

1. **Async Queue** — Downloads run in background with status polling/events
2. **HF Client Injection** — The manager takes `gglib-core`'s `HfClientPort`, so tests hand it a fake Hub (`test_hub.rs`)
3. **Native Only** — Rust HTTP needs nothing installed, so a first download has no prerequisite
4. **Event-Driven** — Progress updates via `AppEventEmitter` for UI decoupling
5. **Automatic Registration** — `ModelRegistrarPort` injected for seamless database integration on download completion
