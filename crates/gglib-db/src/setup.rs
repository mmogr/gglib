//! Opening the library: a new one is made from `schema.sql`, one of this
//! build's generation is opened as it is, and any other is refused.
//!
//! Entry points call [`setup_database`] with the resolved database path, or
//! an app on a phone [`setup_database_setting_aside`].

use anyhow::Result;
use sqlx::{
    Connection, SqliteConnection, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};
use std::path::Path;
use std::time::Duration;

pub use aside::setup_database_setting_aside;
use generation::{Holds, holds};
pub use generation::{NewerLibrary, OlderLibrary, SCHEMA_GENERATION};

#[path = "setup_aside.rs"]
mod aside;
#[path = "setup_generation.rs"]
mod generation;

/// Every table and index of a library, made in one transaction with its
/// stamp.
const SCHEMA: &str = include_str!("schema.sql");

/// Opens the library at `db_path`, making it when the file is new.
///
/// 1. A file of another generation is refused, with [`NewerLibrary`] or
///    [`OlderLibrary`], and left as it was: nothing is written to it or to
///    its `-wal`, its mode is not changed, and no connection to it is left
///    open.
/// 2. The database file, and the directory holding it, are created when
///    missing and made this user's alone (`database_file::prepare`).
/// 3. A file that holds nothing is given the whole schema and this build's
///    generation in one transaction, so a crash or a second process opening
///    it at once never leaves half a library.
/// 4. A file of this generation is opened as it is, and nothing is written.
///
/// # Errors
///
/// When the file cannot be created or opened, the schema cannot be made, or
/// the file is of another generation.
///
/// # Example
///
/// ```rust,no_run
/// use gglib_db::setup_database;
/// use std::path::Path;
///
/// # async fn example() -> anyhow::Result<()> {
/// let pool = setup_database(Path::new("/path/to/gglib.db")).await?;
/// # Ok(())
/// # }
/// ```
pub async fn setup_database(db_path: &Path) -> Result<SqlitePool> {
    crate::sqlite_init::ensure_initialised().await?;
    // What the file holds is read first without writing to it or to its
    // `-wal` (`read_untouched`), and a library of another generation is
    // refused on that reading, before its mode is touched: a read-write
    // connection, closing last, would fold the `-wal` into the file and
    // delete it. A file that reading finds new or of this generation is
    // read again by a read-write connection, which makes the schema in a
    // new one. A reading that fails, as of a file not there yet, decides
    // nothing, and the read-write connection reads it again.
    if let Ok(found @ (Holds::Newer(_) | Holds::Older(_))) = read_untouched(db_path).await {
        opened(found, db_path)?;
    }
    // Private before SQLite opens it to write; `database_file::prepare`
    // says why then.
    crate::database_file::prepare(db_path)?;
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(5))
        .pragma("synchronous", "NORMAL");
    let mut conn = SqliteConnection::connect_with(&options).await?;
    let made = make_or_open(&mut conn, db_path).await;
    conn.close().await?;
    made?;

    Ok(SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?)
}

/// What the file at `db_path` holds, read without writing to it or to its
/// `-wal`.
///
/// A library with nothing in its `-wal` is whole in the file itself, and is
/// read as `SQLite` reads an immutable file: with no lock, and no `-wal` or
/// `-shm` opened or made. One with writes still in its `-wal`, as a gglib
/// that stopped without closing it leaves, is read through them by a
/// read-only connection, which cannot fold them into the file; of the
/// three files it writes only the `-shm`, `SQLite`'s index of the `-wal`,
/// and makes it when it is not there.
async fn read_untouched(db_path: &Path) -> Result<Holds> {
    let in_wal = std::fs::metadata(aside::beside(db_path, "-wal")).is_ok_and(|wal| wal.len() > 0);
    let mut reader = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(db_path)
            .read_only(true)
            .immutable(!in_wal),
    )
    .await?;
    let found = holds(&mut reader).await;
    reader.close().await?;
    found
}

/// Make the schema in the file `conn` opens if it holds nothing, open it as
/// it is if it is of this generation, and refuse it otherwise.
///
/// What the file holds is asked again under the write lock: of two
/// processes that find a new file at once, the second finds the schema the
/// first made and writes nothing.
async fn make_or_open(conn: &mut SqliteConnection, db_path: &Path) -> Result<()> {
    let found = holds(conn).await?;
    if found != Holds::Nothing {
        return opened(found, db_path);
    }
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
    let found = holds(&mut tx).await?;
    if found != Holds::Nothing {
        return opened(found, db_path);
    }
    // Every statement of the file, run as one query: `sqlx::raw_sql` would
    // do the same, but its future is not `Send` inside this one.
    sqlx::Executor::execute(&mut *tx, SCHEMA).await?;
    sqlx::query("INSERT INTO schema_generation (generation) VALUES (?)")
        .bind(SCHEMA_GENERATION)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Whether a file that already holds a schema may be opened: only one of
/// this generation.
fn opened(found: Holds, db_path: &Path) -> Result<()> {
    match found {
        Holds::Nothing | Holds::This => Ok(()),
        Holds::Newer(found) => Err(NewerLibrary { found }.into()),
        Holds::Older(found) => Err(OlderLibrary {
            found,
            db_path: db_path.to_path_buf(),
        }
        .into()),
    }
}

/// Sets up an in-memory `SQLite` database for testing, with the schema a
/// new library gets.
#[cfg(any(test, feature = "test-utils"))]
pub async fn setup_test_database() -> Result<SqlitePool> {
    crate::sqlite_init::ensure_initialised().await?;
    let pool = SqlitePool::connect("sqlite::memory:").await?;
    make_or_open(&mut *pool.acquire().await?, Path::new(":memory:")).await?;
    Ok(pool)
}

/// Writes at `db_path` a database file stamped one generation past this
/// build's, so [`setup_database`] refuses it with [`NewerLibrary`].
#[cfg(any(test, feature = "test-utils"))]
pub async fn write_newer_database(db_path: &Path) -> Result<()> {
    write_stamped(db_path, SCHEMA_GENERATION + 1).await
}

/// Writes at `db_path` a database file stamped one generation below this
/// build's, so [`setup_database`] refuses it with [`OlderLibrary`].
#[cfg(any(test, feature = "test-utils"))]
pub async fn write_older_database(db_path: &Path) -> Result<()> {
    write_stamped(db_path, SCHEMA_GENERATION - 1).await
}

/// A database file at `db_path` holding one table, its stamp of
/// `generation`, written in WAL mode as gglib writes a library. The file is
/// closed when this returns, so nothing is left beside it.
#[cfg(any(test, feature = "test-utils"))]
async fn write_stamped(db_path: &Path, generation: i64) -> Result<()> {
    crate::sqlite_init::ensure_initialised().await?;
    let mut conn = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal),
    )
    .await?;
    sqlx::query("CREATE TABLE schema_generation (generation INTEGER NOT NULL)")
        .execute(&mut conn)
        .await?;
    sqlx::query("INSERT INTO schema_generation (generation) VALUES (?)")
        .bind(generation)
        .execute(&mut conn)
        .await?;
    conn.close().await?;
    Ok(())
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
