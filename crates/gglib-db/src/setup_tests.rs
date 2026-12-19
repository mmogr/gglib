//! Tests for [`super`]: what an open does with a new file, a file of this
//! generation, an older one and a newer one, and with two openers of one new
//! file at once.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sqlx::{Connection, SqliteConnection};

use super::*;

/// One answer of `sql` from `pool`.
async fn scalar(pool: &SqlitePool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

/// The names in `dir`, sorted.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The database file and who may read it, its `-wal` when it has one, and
/// the names of the files beside it, as they are now.
fn on_disk(path: &Path) -> (Vec<u8>, std::fs::Permissions, Option<Vec<u8>>, Vec<String>) {
    let dir = path.parent().unwrap();
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    (
        std::fs::read(path).unwrap(),
        std::fs::metadata(path).unwrap().permissions(),
        std::fs::read(wal).ok(),
        names_in(dir),
    )
}

/// The library at `path` as it is on disk once `statements` are written to
/// it through a connection still open, copied into `copy`: what was written
/// is in the copy's `-wal` and not in its file, as a gglib that stopped
/// without closing its library leaves it. Answers the copy's database file.
async fn left_unclosed(path: &Path, statements: &str, copy: &Path) -> PathBuf {
    let mut open = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal),
    )
    .await
    .unwrap();
    sqlx::raw_sql(statements).execute(&mut open).await.unwrap();
    for name in ["gglib.db", "gglib.db-wal", "gglib.db-shm"] {
        std::fs::copy(path.with_file_name(name), copy.join(name)).unwrap();
    }
    open.close().await.unwrap();
    assert!(std::fs::metadata(copy.join("gglib.db-wal")).unwrap().len() > 0);
    copy.join("gglib.db")
}

/// A WAL-mode file at `path` that holds `statements`, closed when this
/// returns, as gglib leaves a library.
async fn file_holding(path: &Path, statements: &str) {
    let mut conn = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal),
    )
    .await
    .unwrap();
    sqlx::raw_sql(statements).execute(&mut conn).await.unwrap();
    conn.close().await.unwrap();
}

/// Open `path`, which must be refused, and answer the error, having checked
/// that the file and the files beside it are exactly as they were.
async fn refusal_of(path: &Path) -> anyhow::Error {
    let before = on_disk(path);
    let error = setup_database(path)
        .await
        .expect_err("a library of another generation is refused");
    assert_eq!(
        on_disk(path),
        before,
        "the file's bytes and mode and the files beside it are as they were"
    );
    error
}

#[tokio::test]
async fn a_new_library_is_stamped_with_this_generation_and_no_user_version() {
    let dir = tempfile::tempdir().unwrap();
    let pool = setup_database(&dir.path().join("gglib.db")).await.unwrap();

    assert_eq!(
        scalar(&pool, "SELECT generation FROM schema_generation").await,
        SCHEMA_GENERATION
    );
    assert_eq!(
        scalar(&pool, "SELECT COUNT(*) FROM schema_generation").await,
        1
    );
    assert_eq!(scalar(&pool, "PRAGMA user_version").await, 0);
    assert_eq!(SCHEMA_GENERATION, 13);
}

#[tokio::test]
async fn a_library_of_this_generation_is_opened_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gglib.db");
    let first = setup_database(&path).await.unwrap();
    sqlx::query("INSERT INTO chat_conversations (title) VALUES ('kept')")
        .execute(&first)
        .await
        .unwrap();
    let schema = scalar(&first, "PRAGMA schema_version").await;
    first.close().await;

    let again = setup_database(&path).await.unwrap();

    assert_eq!(scalar(&again, "PRAGMA schema_version").await, schema);
    assert_eq!(
        scalar(&again, "SELECT COUNT(*) FROM schema_generation").await,
        1
    );
    assert_eq!(
        scalar(&again, "SELECT COUNT(*) FROM chat_conversations").await,
        1
    );
}

#[tokio::test]
async fn an_older_library_is_refused_named_and_left_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gglib.db");
    write_older_database(&path).await.unwrap();

    let error = refusal_of(&path).await;

    let older = error
        .downcast_ref::<OlderLibrary>()
        .expect("refused as an older library");
    assert_eq!(older.found, SCHEMA_GENERATION - 1);
    assert_eq!(older.db_path, path);
    assert!(
        error.to_string().contains(&path.display().to_string()),
        "{error}"
    );
}

/// A `-wal` that holds nothing, as a library closed and opened again has
/// one, is no reason to read through it: nothing is made beside the file.
#[tokio::test]
async fn an_older_library_beside_an_empty_wal_is_refused_and_left_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gglib.db");
    write_older_database(&path).await.unwrap();
    std::fs::write(dir.path().join("gglib.db-wal"), "").unwrap();

    let error = refusal_of(&path).await;

    assert!(error.is::<OlderLibrary>(), "{error}");
}

#[tokio::test]
async fn a_library_with_tables_and_no_stamp_is_refused_as_older() {
    for (case, statements) in [
        (
            "no stamp table",
            "CREATE TABLE models (id INTEGER PRIMARY KEY);",
        ),
        (
            "a stamp table with no row",
            "CREATE TABLE models (id INTEGER PRIMARY KEY);
             CREATE TABLE schema_generation (generation INTEGER NOT NULL);",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gglib.db");
        file_holding(&path, statements).await;

        let error = refusal_of(&path).await;

        let older = error
            .downcast_ref::<OlderLibrary>()
            .unwrap_or_else(|| panic!("{case}: refused as an older library, got {error}"));
        assert_eq!(older.found, 0, "{case}");
    }
}

#[tokio::test]
async fn a_newer_library_is_refused_and_left_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gglib.db");
    write_newer_database(&path).await.unwrap();

    let error = refusal_of(&path).await;

    let newer = error
        .downcast_ref::<NewerLibrary>()
        .expect("refused as a newer library");
    assert_eq!(newer.found, SCHEMA_GENERATION + 1);
}

/// A connection to `path` that holds its write lock, taken in WAL mode as
/// the openers' pools take theirs.
async fn holding_the_write_lock(path: &Path) -> SqliteConnection {
    let mut conn = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal),
    )
    .await
    .unwrap();
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut conn)
        .await
        .unwrap();
    conn
}

/// Two processes opening one new file at once, the CLI and the daemon at a
/// first start: both get a pool, and the file has one schema and one stamp.
///
/// A third connection holds the write lock while both start, so both read
/// the file as empty before either can make the schema, and both then wait
/// for the lock: the second to get it finds the first's schema.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_openers_of_a_new_file_make_one_schema_and_one_stamp() {
    for round in 0..3 {
        let dir = tempfile::tempdir().unwrap();
        let path: PathBuf = dir.path().join("gglib.db");
        let mut holder = holding_the_write_lock(&path).await;

        let openers = [path.clone(), path.clone()].map(|path| {
            tokio::spawn(async move { setup_database(&path).await.map_err(|e| e.to_string()) })
        });
        // Both read the file and reach the lock within the busy timeout.
        tokio::time::sleep(Duration::from_millis(500)).await;
        sqlx::query("ROLLBACK").execute(&mut holder).await.unwrap();
        holder.close().await.unwrap();

        let mut pools = Vec::new();
        for opener in openers {
            let opened = opener.await.unwrap();
            pools.push(opened.unwrap_or_else(|e| panic!("round {round}: {e}")));
        }
        let pool = &pools[0];
        assert_eq!(
            scalar(pool, "SELECT COUNT(*) FROM schema_generation").await,
            1,
            "round {round}"
        );
        assert_eq!(
            scalar(
                pool,
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'models'"
            )
            .await,
            1,
            "round {round}"
        );
    }
}

/// Registering a model that is already there updates its row and takes no
/// id from the sequence, so the next new model gets the next id, not one
/// past every re-registration.
#[tokio::test]
async fn re_registering_a_model_takes_no_id() {
    use gglib_core::{ModelRepository, NewModel};

    let model = |key: &str| {
        NewModel::new(
            key.to_string(),
            format!("/m/{key}.gguf").into(),
            Some(7.0),
            chrono::Utc::now(),
        )
    };
    let repo = crate::SqliteModelRepository::new(setup_test_database().await.unwrap());

    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(repo.insert(&model("same")).await.unwrap().id);
    }
    ids.push(repo.insert(&model("other")).await.unwrap().id);

    assert_eq!(ids, [1, 1, 1, 2]);
}

/// A removed model's id is not given to the next model, nor a removed tool
/// server's to the next server: what holds an id elsewhere never comes to
/// mean another row.
#[tokio::test]
async fn a_removed_rows_id_is_not_given_again() {
    use gglib_core::{ModelRepository, NewModel};

    let pool = setup_test_database().await.unwrap();
    let repo = crate::SqliteModelRepository::new(pool.clone());
    let model = |key: &str| {
        NewModel::new(
            key.to_string(),
            format!("/m/{key}.gguf").into(),
            Some(7.0),
            chrono::Utc::now(),
        )
    };
    repo.insert(&model("first")).await.unwrap();
    let removed = repo.insert(&model("second")).await.unwrap().id;
    repo.delete(removed).await.unwrap();
    assert!(repo.insert(&model("third")).await.unwrap().id > removed);

    let server = "INSERT INTO mcp_servers (name) VALUES ('a server') RETURNING id";
    scalar(&pool, server).await;
    let removed = scalar(&pool, server).await;
    sqlx::query("DELETE FROM mcp_servers WHERE id = ?")
        .bind(removed)
        .execute(&pool)
        .await
        .unwrap();
    assert!(scalar(&pool, server).await > removed);
}

/// Two folders in `dir`: one for a library held open, one for its copy.
fn held_and_copy(dir: &Path) -> (PathBuf, PathBuf) {
    let (held, copy) = (dir.join("held"), dir.join("copy"));
    std::fs::create_dir(&held).unwrap();
    std::fs::create_dir(&copy).unwrap();
    (held, copy)
}

/// An older library a gglib stopped without closing, with a write in its
/// `-wal` that the file itself does not hold yet: refused, and the file and
/// its `-wal` are as they were.
#[tokio::test]
async fn an_older_library_with_writes_in_its_wal_is_refused_and_left_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let (held, copy) = held_and_copy(dir.path());
    write_older_database(&held.join("gglib.db")).await.unwrap();
    let path = left_unclosed(
        &held.join("gglib.db"),
        "CREATE TABLE chats (id INTEGER PRIMARY KEY)",
        &copy,
    )
    .await;

    let error = refusal_of(&path).await;

    assert!(error.is::<OlderLibrary>(), "{error}");
}

/// An older library whose every write is still in its `-wal`, as an older
/// gglib's first command leaves the one it made: the file itself holds no
/// table. Refused as the generation the `-wal` holds, and the file and its
/// `-wal` are as they were.
#[tokio::test]
async fn an_older_library_held_only_in_its_wal_is_refused_and_left_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let (held, copy) = held_and_copy(dir.path());
    let stamp = SCHEMA_GENERATION - 1;
    let path = left_unclosed(
        &held.join("gglib.db"),
        &format!(
            "CREATE TABLE schema_generation (generation INTEGER NOT NULL);
             INSERT INTO schema_generation (generation) VALUES ({stamp});
             CREATE TABLE chats (id INTEGER PRIMARY KEY)"
        ),
        &copy,
    )
    .await;

    let error = refusal_of(&path).await;

    let older = error
        .downcast_ref::<OlderLibrary>()
        .expect("refused as an older library");
    assert_eq!(older.found, stamp);
}
