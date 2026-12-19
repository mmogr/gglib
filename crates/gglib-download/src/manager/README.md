# manager

<!-- module-docs:start -->

Download manager implementation.

This module provides the concrete implementation of `DownloadManagerPort`
with a long-lived runner, lease-based state management, and clean separation
between the worker (core download logic) and publishing (the queue snapshot).

# Architecture

- **Manager**: Orchestrates queue, leases, and worker lifecycle
- **Worker**: Executes downloads, writes only to `watch::Sender` (no events):
  the file's progress, and a note standing in for it (e.g. a reconnect after
  a quiet connection)
- **Meter** (`meter.rs`): One per download, from its first file to its last.
  It carries the bytes of the files already in, so the download's bytes never
  fall back at a file boundary, and feeds the speed the bytes received and the
  time remaining the bytes on disk. A task samples the worker's channel into
  it four times a second and publishes. The meter is dropped when its
  download ends, so a download queued again counts from nothing
- **Publishing** (`publish.rs`): One builder makes the queue snapshot for the
  REST route and the event stream alike. Every snapshot takes the next
  `revision` under the publish mutex, which is held until the snapshot is
  sent, so they leave in order. A snapshot is published when the queue
  changes, on every meter tick, and at each change of phase: `Downloading`,
  then `Registering` once the last file is in
- **Destination** (`paths.rs`): A download goes under the models directory
  current as its first file starts: the one `resolve_models_dir` answers then,
  unless the manager's config names one. The files after it go under the same
  one, and it is dropped when the download ends. So the next download goes
  where the directory resolves then, which follows one stored while the
  manager runs, from the settings page or by `gglib config set models-dir`,
  and a download part fetched is not split across two
- **Ending** (`ending.rs`): A download ends as a whole, in one place,
  `end_download`: its files still pending leave the queue, its group is closed
  in the tracker, its meter and its models directory are dropped, and its
  outcome joins the queue's finished list and the run's summary, all under
  one queue guard, the one that takes its file out of `active`. One event
  then says so. It ends when its last file is registered, when a file of it
  fails, or when the user stops it. A model the library refuses is a failed
  download
- **Stopping**: A download waiting, or between two of its files, ends at once
  as cancelled. One with a file being fetched has its worker told to stop and
  ends when the worker returns: cancelled whatever the worker answered, and
  never registered. Cancelling and removing both do this; removing a download
  that has already ended drops its finished entry. Cancelling everything ends
  each download with its own outcome. A cancel can come too late: once the
  download's last file has landed and its model is being registered, or once
  a file of it has failed, it ends completed or failed as it was going to,
  and the cancel is still accepted
- **Tracker** (`shard_group_tracker.rs`): Counts a group's files in. A group
  that was closed stays closed to a file landing late
- **Group**: A model is queued as one group of files (`enqueue.rs`): its weights,
  then the projector fetched with them, then an image model's companions.
  Each queued file carries its own resolved file, with the repository and
  commit it is fetched at, and the whole resolution, which the model is
  registered from: the download's own commit and its repository's tags,
  with no request to the Hub. The runner fetches one file at a time
  (`run_loop`), so two downloads never write one destination at once. The
  group is registered once every file is on disk (`group_completion.rs`), with
  the weights as the model's files and the projector and companions handed to
  the registrar apart, to be linked. A projector's or a companion's bytes are
  the model's progress, and its row reads `projector` or the companion's role
  (`vae`), never a shard. The completion message says what the registrar
  answered: a projector it did not link, the companions it linked and each it
  did not, and weights the GGUF reader refused, which are in the library
  without their details.
- **Upgrade** (`enqueue.rs`): A model in the library fetched again at the
  commit its repository is at as it is resolved, queued as a group like any
  other, so its row is in the snapshot and a cancel stops it. Its files are
  the model's own repository's, the weights and the projector; companions
  are not fetched again. A file on disk that hashes to the listed SHA-256 is
  kept; one of other bytes stays until its new copy is in place. Once the
  last is in, the registrar's upgrade step rewrites the model's row,
  recording the commit, and the model is announced as updated. The files are replaced one at a time,
  so an upgrade stopped part-way leaves the model's files of two revisions
  under a row that still names the old one.
- **Companions**: The resolver reads the first 1 MiB of an image model's
  weights to know its family before anything is fetched, so its companions,
  and their bytes, are in the group from the start. A companion is fetched
  from its own repository into that repository's folder (`paths.rs`), one
  place whichever model's download asks, under the download's one id and
  completion key; a second model of the family finds it there and fetches
  nothing. A file on disk is kept when it is the listed size, and a `.gguf`
  only when it starts as one: a safetensors companion has no magic. With no
  quantization asked, an image repository takes the largest variant whose
  weights fit, as any repository takes the largest that fits.
- **Running download**: The group being fetched, or the one between two of its
  files (`running.rs`). The queue snapshot has it as `active`, at position 1,
  across its file boundaries, read from its meter; every other group is one
  waiting row. A group is queued once: a repeat request attaches to it.

# Concurrency Model

- Single long-lived runner (never resets `runner_started`)
- `Notify` for efficient wake-on-work
- Lease tokens prevent stale finalize commits
- Lock order: publish → queue → active → tracker → meters (consistent
  everywhere); the meters are a std mutex, never held across an await, and so
  are the started downloads' directories, taken with no other std mutex held
- A file is started under the queue lock, so it is never off the queue and
  not yet active

<!-- module-docs:end -->
