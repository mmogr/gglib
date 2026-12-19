//! Tests for [`super`]: what each refusal says, and the schema snapshot that
//! keeps [`SCHEMA_GENERATION`] honest.

use std::path::PathBuf;

use super::{NewerLibrary, OlderLibrary, SCHEMA_GENERATION};
use crate::setup::setup_database;

#[test]
fn the_refusal_of_an_older_library_names_the_file_and_how_to_start_a_new_one() {
    let db = PathBuf::from("/Users/me/Library/Application Support/gglib/data/gglib.db");
    let said = OlderLibrary {
        found: 11,
        db_path: db.clone(),
    }
    .to_string();

    let db = db.display();
    for part in [
        format!(
            "made by an older gglib (schema generation 11; this gglib makes {SCHEMA_GENERATION})"
        ),
        "it is not converted. Nothing has been changed.".to_owned(),
        "run the gglib that made it".to_owned(),
        "quit the gglib desktop app, run `gglib daemon stop`".to_owned(),
        format!("move {db} aside, and {db}-wal and {db}-shm with it if they are beside it"),
        "chats, settings, tool servers, paired devices, or benchmark, compare and tune history"
            .to_owned(),
        "The model files are not touched: download each model again, and gglib checks the \
         files already on disk and keeps those that match."
            .to_owned(),
        "GGLIB_DATA_DIR and GGLIB_DAEMON_PORT".to_owned(),
    ] {
        assert!(said.contains(&part), "{part:?} in {said}");
    }
}

#[test]
fn a_library_with_no_stamp_is_said_to_have_no_generation() {
    let said = OlderLibrary {
        found: 0,
        db_path: PathBuf::from("gglib.db"),
    }
    .to_string();

    assert!(
        said.contains("(no schema generation; this gglib makes"),
        "{said}"
    );
    assert!(!said.contains("generation 0"), "{said}");
}

#[test]
fn the_refusal_of_a_newer_library_says_which_generation_it_is() {
    let said = NewerLibrary { found: 99 }.to_string();

    assert!(
        said.contains(&format!(
            "newer gglib (schema generation 99; this build knows {SCHEMA_GENERATION})"
        )),
        "{said}"
    );
}

/// The schema a new library gets, as `schema_snapshot.sql` holds it after
/// its first line.
async fn snapshot() -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let pool = setup_database(&dir.path().join("gglib.db"))
        .await
        .expect("a new library");
    let statements: Vec<String> = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master
         WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%'
         ORDER BY type, name",
    )
    .fetch_all(&pool)
    .await
    .expect("schema");
    pool.close().await;
    let mut out = String::from("\n");
    for sql in statements {
        out.push_str(sql.trim());
        out.push_str(";\n\n");
    }
    out
}

/// The generation a snapshot file was written at, from its first line.
fn snapshot_generation(file: &str) -> Option<i64> {
    file.lines()
        .next()?
        .strip_prefix("-- generation ")?
        .trim()
        .parse()
        .ok()
}

#[tokio::test]
async fn schema_snapshot() {
    const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/schema_snapshot.sql");
    let committed = std::fs::read_to_string(PATH).unwrap_or_default();
    let committed_generation = snapshot_generation(&committed);
    let committed_body = committed.split_once('\n').map_or("", |(_, body)| body);
    let current = snapshot().await;

    if std::env::var_os("GGLIB_UPDATE_SCHEMA_SNAPSHOT").is_some() {
        assert!(
            committed_body == current || committed_generation != Some(SCHEMA_GENERATION),
            "the schema changed but SCHEMA_GENERATION is still {SCHEMA_GENERATION}: \
             raise it in setup_generation.rs first"
        );
        std::fs::write(
            PATH,
            format!("-- generation {SCHEMA_GENERATION}\n{current}"),
        )
        .expect("write the snapshot");
        return;
    }

    assert_eq!(
        committed_generation,
        Some(SCHEMA_GENERATION),
        "schema_snapshot.sql was written at another generation. Rewrite it with \
         GGLIB_UPDATE_SCHEMA_SNAPSHOT=1 cargo test -p gglib-db schema_snapshot"
    );
    assert!(
        committed_body == current,
        "the database schema changed. Raise SCHEMA_GENERATION in setup_generation.rs, then \
         rewrite the snapshot with GGLIB_UPDATE_SCHEMA_SNAPSHOT=1 cargo test -p gglib-db \
         schema_snapshot"
    );
}
