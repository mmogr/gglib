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
  then says so. It ends when its model is registered, when a file of it
  fails, or when the user stops it. A model the library refuses is a failed
  download
- **Stopping**: A download waiting, or between two of its files, ends at once
  as cancelled. One with a file being fetched has its worker told to stop and
  ends when the worker returns: cancelled whatever the worker answered, and
  never registered. Cancelling and removing both do this; removing a download
  that has already ended drops its finished entry. Cancelling everything ends
  each download with its own outcome. A cancel can come too late: once the
  download's last file is verified and they are being put in place, or once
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
  group is registered once every file is verified (`group_completion.rs`), with
  the weights as the model's files and the projector and companions handed to
  the registrar apart, to be linked. A projector's or a companion's bytes are
  the model's progress, and its row reads `projector` or the companion's role
  (`vae`), never a shard. The completion message says what the registrar
  answered: a projector it did not link, the companions it linked and each it
  did not, and weights the GGUF reader refused, which are in the library
  without their details.
- **Update** (`update.rs`): A model in the library brought to what its
  repository holds as it is resolved, queued as a group like any other, so
  its row is in the snapshot and a cancel stops it. It is asked for by the
  model's id, or by downloading a variant the library has, and is the
  library's model whose first weights file is in that variant; one whose files
  would be another model's is refused before anything is fetched. Its files
  are the variant's weights, the projector, and of an image model's companions
  each one a download brought and each one it has none of, and go where the
  model has them. It is refused before the first fetch when it would delete a
  file a model being served uses
- **Beside** (`beside.rs`): A model whose file its owner pointed elsewhere
  stays there when every weights file of the update is beside it, hashing to
  what the Hub lists. Otherwise the whole model goes to the models directory,
  and its old file is left
- **Room** (`room.rs`): Before each fetch of an update, the bytes certain to
  be still to come, less the parts already there, are compared with what the
  disk has free, where the config says how to read it
- **Landing** (`landing.rs`): Once every file is verified, the download's
  files are put in place and its model is registered, both or neither. A model
  being served that uses a file to be replaced or deleted stops it first. An
  update then deletes what it left behind, by `gglib-core`'s closed rule:
  files the model's old records name as its weights or projector in its own
  folder, that no model uses, each with the copy a swap set aside of it. Each
  is compared with the files in use as the file system tells them apart, just
  before it is deleted: on a disk that ignores case, the old name of a renamed
  file is the new file. Its message counts the files downloaded, already
  matching and removed
- **Swap** (`swap.rs`): Each old file is set aside as `<file>.replaced`, by a
  hard link where the file system has them, and the new one renamed in, once
  each file that was there already is found to be as it was read. A
  rename or a registration that fails puts every old file back and stages
  every new one again. A process killed half-way leaves both, and the next
  download keeps the new files by their SHA-256 and clears the copies
- **Companions**: The resolver reads the first 1 MiB of an image model's
  weights to know its family before anything is fetched, so its companions,
  and their bytes, are in the group from the start. A companion is fetched
  from its own repository into that repository's folder (`paths.rs`), one
  place whichever model's download asks, under the download's one id and
  completion key; a second model of the family finds it there and fetches
  nothing. With no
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
