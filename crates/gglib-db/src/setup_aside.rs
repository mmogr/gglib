//! Opening the library on a device where nobody can move a file: an older
//! library is set aside, under `<db>.old`, and a new one made in its place.
//!
//! A `#[path]` child of `setup.rs`. The desktop refuses an older library and
//! says how to move it aside ([`super::setup_database`]); an app on a phone
//! calls [`setup_database_setting_aside`] instead.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use super::{OlderLibrary, setup_database};

/// Held while one open of this process sets a library aside, so a second
/// open made at once waits, and then finds the new library rather than
/// setting it aside too.
static SETTING_ASIDE: Mutex<()> = Mutex::const_new(());

/// [`setup_database`], but a library an older build made is set aside and a
/// new one opened in its place.
///
/// The database is renamed to `<db>.old`, its `-shm` and `-wal`, when they
/// are beside it, to `<db>.old-shm` and `<db>.old-wal`, each replacing what
/// is there. The sidecars go first, so a stop part-way never leaves a new
/// database beside an old write-ahead log, and an earlier set-aside's
/// sidecar with no counterpart now is removed, so it never sits beside a
/// later set-aside's database. A stop between the `-wal`'s rename and the
/// database's leaves the database with no `-wal`: the next open sets it
/// aside as it is, without what was only in that `-wal`, or, when all it
/// held was there, makes the new library in it. Nothing else in the folder
/// is touched.
///
/// # Errors
///
/// As [`setup_database`], except for [`OlderLibrary`]; and when a file
/// cannot be renamed.
pub async fn setup_database_setting_aside(db_path: &Path) -> Result<SqlitePool> {
    match setup_database(db_path).await {
        Err(error) if error.is::<OlderLibrary>() => {}
        opened => return opened,
    }
    let _setting_aside = SETTING_ASIDE.lock().await;
    // Another open may have set it aside while this one waited.
    match setup_database(db_path).await {
        Err(error) if error.is::<OlderLibrary>() => {}
        opened => return opened,
    }
    set_aside(db_path)
        .with_context(|| format!("setting the older library {} aside", db_path.display()))?;
    tracing::info!(db = %db_path.display(), "set an older library aside");
    setup_database(db_path).await
}

/// `db_path` with `suffix` after its file name.
pub(super) fn beside(db_path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(db_path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// Rename the database at `db_path` and its sidecars to their `.old` names.
fn set_aside(db_path: &Path) -> io::Result<()> {
    for sidecar in ["-shm", "-wal"] {
        let (from, to) = (
            beside(db_path, sidecar),
            beside(db_path, &format!(".old{sidecar}")),
        );
        match std::fs::rename(&from, &to) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => match std::fs::remove_file(&to) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            },
            Err(e) => return Err(e),
        }
    }
    std::fs::rename(db_path, beside(db_path, ".old"))
}

#[cfg(test)]
#[path = "setup_aside_tests.rs"]
mod tests;
