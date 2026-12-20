# gglib-db

<!-- crate-header:start -->
![Tests](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-db-tests.json) ![Coverage](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-db-coverage.json) ![LOC](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-db-loc.json) ![Complexity](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-db-complexity.json)

Layer: **infrastructure** · [workspace diagram](../README.md#architecture-overview)
<!-- crate-header:end -->

`SQLite` repository implementations for gglib domain types.

One database behind every surface, which is why a model tagged in the GUI is
tagged for the proxy too, and why per-model inference defaults survive a
restart.

## Architecture

This crate is in the **Infrastructure Layer** — it implements the repository ports defined in `gglib-core`.

## Internal Structure

```text
┌─────────────────────────────────────────────────────────────────────────────────────┐
│                                 gglib-db                                            │
├─────────────────────────────────────────────────────────────────────────────────────┤
│                                                                                     │
│  ┌─────────────────────────────────────────────────────────────────────────────┐    │
│  │                           repositories/                                     │    │
│  │                                                                             │    │
│  │   sqlite_model_repository.rs          SqliteModelRepository                 │    │
│  │   sqlite_mcp_repository.rs            SqliteMcpRepository                   │    │
│  │   sqlite_chat_history_repository.rs   SqliteChatHistoryRepository           │    │
│  │   sqlite_settings_repository.rs       SqliteSettingsRepository              │    │
│  │   sqlite_benchmark_repository.rs      SqliteBenchmarkRepository             │    │
│  │   sqlite_attachment_store.rs          SqliteAttachmentStore                 │    │
│  │   sqlite_loop_guard_trip_log.rs       SqliteLoopGuardTripLog                │    │
│  │   model_files_repository.rs           ModelFilesRepository                  │    │
│  └─────────────────────────────────────────────────────────────────────────────┘    │
│                                                                                     │
│  ┌───────────────┐  ┌───────────────┐                                               │
│  │   factory.rs  │  │   setup.rs    │                                               │
│  │  Connection   │  │  schema.sql,  │                                               │
│  │   pooling     │  │  open, refuse │                                               │
│  └───────────────┘  └───────────────┘                                               │
│                                                                                     │
└─────────────────────────────────────────────────────────────────────────────────────┘
                                          │
                                depends on
                                          ▼
                              ┌───────────────────┐
                              │    gglib-core     │
                              │  (port traits)    │
                              └───────────────────┘
```

**Module Descriptions:**
- **`daemon_startup.rs`** — What the daemon, and only the daemon, puts right when it starts: a benchmark run a crash left `running`, and stored images no message carries
- **`database_file.rs`** — The database and its directory made private to this user before `SQLite` opens them
- **`factory.rs`** — Database connection factory and pooling
- **`loop_guard_trip_writer.rs`** — The loop guard's batched writer: the sink the proxy records into, and the task that writes and prunes the log
- **`schema.sql`** — Every table and index of a library, as a new one is made
- **`setup.rs`** — The open: a new file is given `schema.sql` and its stamp in one transaction, a file of this generation is opened as it is, any other is refused and left as it was
- **`setup_aside.rs`** — The open an app on a phone asks for: an older library renamed to `<db>.old`, its `-shm` and `-wal` first, and a new one made, one process-wide lock around it
- **`setup_generation.rs`** — The schema generation, one number in its own `schema_generation` table that says which build's schema a file carries, and the two refusals, `NewerLibrary` and `OlderLibrary`
- **`sqlite_init.rs`** — `SQLite` initialised once, on one thread, before `setup_database` or `setup_test_database` opens a pool
- **`repositories/`** — `SQLite` implementations of all repository ports

## Features

- **Async `SQLite`** — Uses `sqlx` with async/await for non-blocking database access
- **Trait Implementations** — Each repository implements its `gglib-core` port trait
- **Connection Pooling** — Factory provides pooled connections for concurrent access
- **One schema** — A new library is made from `schema.sql` on its first open; a library of another generation is refused, never altered

## Usage

```rust,no_run
use gglib_db::setup_database;
use gglib_db::repositories::SqliteModelRepository;
use gglib_core::ports::ModelRepository;
use std::path::Path;

async fn example() {
    // Open the library, making it when the file is new.
    let pool = setup_database(Path::new("gglib.db")).await.unwrap();

    // Use repository via trait
    let repo = SqliteModelRepository::new(pool);
    let models = repo.list().await.unwrap();
}
```

## Design Decisions

1. **Port Pattern** — Repositories implement traits from `gglib-core`, not local traits
2. **No Domain Logic** — Pure data access; business logic stays in `gglib-core::services` — except the loop guard log's writer, which owns its batching and pruning; the retention length comes from `gglib-core`
3. **Pooled Connections** — All adapters share a connection pool for efficiency

## The schema

`schema.sql` is the whole schema of a library. `setup_database()` reads what
the file holds before it writes anything:

- **Nothing:** `schema.sql` and the stamp of `SCHEMA_GENERATION` are written in
  one `BEGIN IMMEDIATE` transaction, and what the file holds is asked again
  under that lock. A crash part-way leaves an empty file, and of two processes
  opening a new file at once, the CLI and the daemon at a first start, the
  second finds the first's schema and writes nothing.
- **This generation:** opened as it is; nothing is written.
- **A newer generation:** refused with `NewerLibrary`.
- **An older generation, or tables and no stamp:** refused with `OlderLibrary`,
  whose text names the file and how to start a new library.

A refused file is left as it was. What it holds is read first without writing
to it or to its `-wal`: as an immutable file, with no lock, when the `-wal`
holds nothing, and through the `-wal` by a read-only connection when a gglib
that stopped without closing the library left writes there, which writes only
the `-shm`, `SQLite`'s index of the `-wal`, and makes it when it is not there. A
file that reading finds new or of this generation is read again by a read-write
connection before anything is made. An app on a
phone, where nobody can move a file, opens with `setup_database_setting_aside()`
instead, which renames an older library to `<db>.old` and makes a new one. No
library is converted from one generation to another;
until 1.0.0 a change to the schema makes a new library. `schema_snapshot.sql`,
which a test compares against a new library, fails until `SCHEMA_GENERATION`
is raised with the change.

**Opening deletes no user data.** This crate deletes rows on its own in two
places. The loop guard's log is pruned by its writer, by age (90 days, today
included) and by a row cap, whole days at a time. A stored image no message
carries, last stored more than a day ago, is deleted when the daemon starts,
and only then. An image is stored before the message that names it is saved,
and the CLI stores one in its own process and may then start the daemon, so an
unlinked image must outlive both an open of the database and a daemon's start;
storing the same image again starts its day again.

**A model id is never reused.** `models.id` is `INTEGER PRIMARY KEY
AUTOINCREMENT`, so removing a model never frees its id for the next one: an id
kept in a conversation, a benchmark run, the default-model setting or on
another machine names that model or none. Registering a model that is already
there binds the row's own id, so an update takes no id from the sequence
either.

**A model's key is what it is.** A model downloaded from the Hub is keyed
`hf:<repo>#<variant>`, its repository and the path of its first file there less
`.gguf` and the shard's index, with the shard total kept: `X.gguf` and a split
`X` in one repository are two models. The label a repository gives the variant
is stored and is not in the key, because it is cut from every name in the
repository and changes when they do. The schema refuses a row with a repository
and no label. Any other model is keyed by its path.

**One write registers a model.** `SqliteModelRepository::store` writes the row,
its links, its file records and other models' records of the same files in one
transaction. It goes into the row named, or the one with its key, or a new one,
and says beside each column what it keeps of a row that is there.

A split model's row holds its first shard, and `find_by_path`
finds a later shard as that model from the first shard's name.

**A model's columns are read by their form.** The ones whose form never varies
(the dates, the numbers, the tags and the metadata) are read strictly: a value
that does not decode is an error naming the model and the column. The ones a
newer build of the same generation may write values into that this one does
not know (`image_family`, `defaults_origin`, the three settings blobs and
`capabilities`) read such a value as unset, and an edit to another field keeps
it.

**An error from a query is never discarded.** `scripts/check_swallowed_db_errors.sh`
fails the build on `let _ =` or `.ok();` over a query.

## Testing

All tests are inline `#[cfg(test)]` blocks or `_tests.rs` siblings living alongside their
respective implementations, except three under `tests/` that need a real database on disk:
`tests/file_modes.rs`, which checks its modes through the public `setup_database()` as a caller
opens it; `tests/settings_writes.rs`, which runs two settings writers against one file
through pools of their own, as the daemon and the CLI are; and `tests/loop_guard_writer_race.rs`,
which races scans against the loop guard writer's stop in a database file of its own per round.

### Test harness

Use `setup_test_database()` (feature-gated under `test-utils`) for the test harness.
`setup_test_database()` creates an in-memory `SQLite` database and makes `schema.sql` in it as a
new library gets it, so every test exercises the real schema including all columns and CHECK
constraints. `write_older_database()` and `write_newer_database()` write a file of the generation
below and above this build's, for a test of a refused library.

```rust,no_run
#[cfg(test)]
mod tests {
    use crate::setup::setup_test_database;
    use super::*;

    #[tokio::test]
    async fn example() {
        let pool = setup_test_database().await.unwrap();
        let repo = SqliteModelRepository::new(pool);
        // ...
    }
}
```

### Coverage at a glance

| Repository | Tests |
|---|---|
| `SqliteModelRepository` | insert/list, get_by_id, get_by_name, update, delete, not-found errors, upsert dedup, an upsert takes no id, the key of a Hub model, a registration into a named row, one whose files another row holds and one whose row is gone refused, a Hub row without a label refused, a later shard found as its model, strict and lenient reads |
| `SqliteChatHistoryRepository` | create/list conversations, get by id, count, update title, delete, messages round-trip, update/delete messages |
| `SqliteMcpRepository` | insert/get/list/update/delete servers, a failed insert or update leaving nothing partial, a row written by SQL read back, a database holding two servers of one name |
| `SqliteSettingsRepository` | load empty, save and load, clear individual fields |
| `SqliteBenchmarkRepository` | `applied_json` through both read paths, an agentic run's type and report round-trip |
| `SqliteAttachmentStore` | an image's facts and bytes read back, one id stored twice is one row, storing again moves its last-stored time, an unknown id, a store failure, ids found by their start |
| `model_file_rows` | a model's records written with its row and read back in file order, written again in place of the old, a component the model does not link given none, another model's record of the same file given its size and SHA-256, a record that fails taking the whole write with it |
| `ModelFilesRepository` | a database failure is a storage error in its words |
| `SqliteLoopGuardTripLog` | summary over both tables — a scanned day with no trips, and a trip whose scan was lost — detectors and models apart, the window, a second flush adding to a day, pruning by age and by cap, no text in any column |

