//! Tests for [`super`]: an older library set aside with its sidecars, an
//! earlier set-aside replaced, a second open that changes nothing, and two
//! opens at once that set aside one library.

use std::path::Path;
use std::time::Duration;

use super::*;
use crate::setup::{SCHEMA_GENERATION, write_older_database};

/// One answer of `sql` from `pool`.
async fn scalar(pool: &SqlitePool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn the_sidecars_go_with_it_and_an_earlier_set_asides_leftover_goes() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("gglib.db");
    for (name, bytes) in [
        ("gglib.db", "the database"),
        ("gglib.db-wal", "its log"),
        ("gglib.db.old", "an earlier database"),
        ("gglib.db.old-wal", "an earlier log"),
        ("gglib.db.old-shm", "an earlier index"),
    ] {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }

    set_aside(&db).unwrap();

    assert_eq!(read(&dir.path().join("gglib.db.old")), b"the database");
    assert_eq!(read(&dir.path().join("gglib.db.old-wal")), b"its log");
    let mut left: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        ["gglib.db.old", "gglib.db.old-wal"],
        "no -shm was beside the database, so the earlier one goes"
    );
}

/// The database is the last to go: when its `-wal` cannot be renamed, the
/// database is still where it was, beside that `-wal`.
#[test]
fn the_database_stays_until_its_sidecars_have_gone() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("gglib.db");
    std::fs::write(&db, "the database").unwrap();
    std::fs::write(dir.path().join("gglib.db-wal"), "its log").unwrap();
    let in_the_way = dir.path().join("gglib.db.old-wal");
    std::fs::create_dir(&in_the_way).unwrap();
    std::fs::write(in_the_way.join("kept"), "").unwrap();

    set_aside(&db).expect_err("a `-wal` that cannot be renamed stops the set-aside");

    assert_eq!(read(&db), b"the database");
    assert_eq!(read(&dir.path().join("gglib.db-wal")), b"its log");
    assert!(!dir.path().join("gglib.db.old").exists());
}

#[tokio::test]
async fn an_older_library_is_set_aside_and_a_new_one_opens() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("gglib.db");
    let models = dir.path().join("models");
    std::fs::create_dir(&models).unwrap();
    std::fs::write(models.join("model.gguf"), b"weights").unwrap();
    std::fs::write(dir.path().join("gglib.db.old"), b"an earlier set-aside").unwrap();
    write_older_database(&db).await.unwrap();
    let older = read(&db);

    let pool = setup_database_setting_aside(&db).await.unwrap();

    assert_eq!(
        scalar(&pool, "SELECT generation FROM schema_generation").await,
        SCHEMA_GENERATION
    );
    assert_eq!(
        read(&dir.path().join("gglib.db.old")),
        older,
        "the older library replaces the earlier set-aside"
    );
    assert_eq!(read(&models.join("model.gguf")), b"weights");

    // Opening again changes nothing.
    sqlx::query("INSERT INTO chat_conversations (title) VALUES ('kept')")
        .execute(&pool)
        .await
        .unwrap();
    let again = setup_database_setting_aside(&db).await.unwrap();
    assert_eq!(read(&dir.path().join("gglib.db.old")), older);
    assert_eq!(
        scalar(&again, "SELECT COUNT(*) FROM chat_conversations").await,
        1
    );
}

/// Two opens of one older library at once, as an app trying again while its
/// first open is still out: both get the new library, and the older one is
/// what is set aside, not the new one.
///
/// The test holds the lock, so both opens find the older library before
/// either may set it aside.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_opens_at_once_set_aside_one_library() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("gglib.db");
    write_older_database(&db).await.unwrap();
    let older = read(&db);

    let held = SETTING_ASIDE.lock().await;
    let opens = [db.clone(), db.clone()].map(|db| {
        tokio::spawn(async move {
            setup_database_setting_aside(&db)
                .await
                .map_err(|e| e.to_string())
        })
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(held);

    for open in opens {
        let pool = open.await.unwrap().unwrap();
        assert_eq!(
            scalar(&pool, "SELECT generation FROM schema_generation").await,
            SCHEMA_GENERATION
        );
    }
    assert_eq!(read(&dir.path().join("gglib.db.old")), older);
}
