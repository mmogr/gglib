//! The schema generation: one number that says which build's schema a
//! database file carries, and the refusal of every other.
//!
//! Every gglib build on a machine opens the same database, a packaged
//! install and one built from a checkout alike. A build opens exactly the
//! generation it makes, [`SCHEMA_GENERATION`]: a library another generation
//! wrote is never altered to fit. A newer one is refused with
//! [`NewerLibrary`], an older one with [`OlderLibrary`], and either refusal
//! leaves the file as it was.
//!
//! The generation is kept in a table of its own, `schema_generation`, which
//! `schema.sql` makes and the transaction that makes the schema stamps.
//! [`SCHEMA_GENERATION`] is kept honest by `schema_snapshot.sql`: the schema
//! a new library gets, which a test compares against. A change to the schema
//! fails that test until the generation is raised and the snapshot rewritten.

use std::path::PathBuf;

use anyhow::Result;
use sqlx::SqliteConnection;

/// The generation of the schema `schema.sql` makes.
///
/// Raise it by one whenever that schema changes in any way, a table, a
/// column or an index, and whenever the form of what a row stores changes.
/// Then rewrite the snapshot with
/// `GGLIB_UPDATE_SCHEMA_SNAPSHOT=1 cargo test -p gglib-db schema_snapshot`.
pub const SCHEMA_GENERATION: i64 = 13;

/// What a database file holds, as an open reads it before writing anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Holds {
    /// No table, index or anything else: a file no build has written to.
    Nothing,
    /// The schema of this generation.
    This,
    /// A schema stamped with a later generation.
    Newer(i64),
    /// A schema stamped with an earlier generation, or, as `0`, a file that
    /// holds something and no stamp.
    Older(i64),
}

/// What the file `conn` opens holds.
pub(super) async fn holds(conn: &mut SqliteConnection) -> Result<Holds> {
    let objects = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM sqlite_master")
        .fetch_one(&mut *conn)
        .await?;
    if objects == 0 {
        return Ok(Holds::Nothing);
    }
    let has_table = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_generation'",
    )
    .fetch_one(&mut *conn)
    .await?;
    let stamp = if has_table == 0 {
        None
    } else {
        // `MAX` over no rows is one NULL row.
        sqlx::query_scalar::<_, Option<i64>>("SELECT MAX(generation) FROM schema_generation")
            .fetch_one(&mut *conn)
            .await?
    };
    Ok(match stamp {
        Some(found) if found == SCHEMA_GENERATION => Holds::This,
        Some(found) if found > SCHEMA_GENERATION => Holds::Newer(found),
        Some(found) => Holds::Older(found),
        None => Holds::Older(0),
    })
}

/// A library a newer build has written, which this build refuses.
///
/// It reads as the whole refusal. A caller that can do better than refuse,
/// as the CLI does when another gglib on the machine opens the library,
/// finds it in the error with `downcast_ref`.
#[derive(Debug)]
pub struct NewerLibrary {
    /// The generation the library is stamped with.
    pub found: i64,
}

impl std::fmt::Display for NewerLibrary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let found = self.found;
        write!(
            f,
            "this gglib library was last opened by a newer gglib (schema generation {found}; \
             this build knows {SCHEMA_GENERATION}). Run the newer gglib, or upgrade this one. \
             To keep a development build's library apart from your installed one, set \
             GGLIB_DATA_DIR and GGLIB_DAEMON_PORT for it."
        )
    }
}

impl std::error::Error for NewerLibrary {}

/// A library an older build has written, which this build refuses, leaving
/// it as it was.
///
/// It reads as the whole refusal: what the file is, that nothing was
/// changed, and how to start a new library.
#[derive(Debug)]
pub struct OlderLibrary {
    /// The generation the library is stamped with, or `0` when it holds
    /// tables and no stamp.
    pub found: i64,
    /// The database file.
    pub db_path: PathBuf,
}

impl std::fmt::Display for OlderLibrary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let made = match self.found {
            0 => "no schema generation".to_owned(),
            found => format!("schema generation {found}"),
        };
        let db = self.db_path.display();
        write!(
            f,
            "this gglib library was made by an older gglib ({made}; this gglib makes \
             {SCHEMA_GENERATION}), and it is not converted. Nothing has been changed. To keep \
             using it, run the gglib that made it. To start a new library with this gglib: \
             quit the gglib desktop app, run `gglib daemon stop`, then move {db} aside, and \
             {db}-wal and {db}-shm with it if they are beside it. gglib then makes a new \
             library, without the old one's chats, settings, tool servers, paired devices, or \
             benchmark, compare and tune history. The model files are not touched: download \
             each model again, and gglib checks the files already on disk and keeps those \
             that match. To give a development build a library of its own, set \
             GGLIB_DATA_DIR and GGLIB_DAEMON_PORT for it."
        )
    }
}

impl std::error::Error for OlderLibrary {}

#[cfg(test)]
#[path = "setup_generation_tests.rs"]
mod tests;
