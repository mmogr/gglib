//! The `SQLite` settings repository reading rows another build of this
//! schema generation wrote: a setting is a row of its own, so adding or
//! removing one changes no table, and builds of one generation may differ
//! in their settings. A row for a field this build has not is passed over,
//! and a field with no row reads as unset.

use super::*;

/// A library a build without these fields wrote has no rows for them.
/// `Settings` is `#[serde(default)]` with `Option` fields, so the absent
/// rows deserialize to `None` rather than failing the whole load.
#[tokio::test]
async fn test_load_tolerates_rows_written_before_new_fields_existed() {
    let pool = crate::setup_test_database().await.unwrap();
    let repo = SqliteSettingsRepository::new(pool.clone());

    // Simulate a pre-existing DB: only an old key is present.
    sqlx::query(
        "INSERT INTO settings_kv (key, value, updated_at) VALUES ('proxy_port', '9090', '')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let loaded = repo.load().await.expect("older row sets still load");
    assert_eq!(loaded.proxy_port, Some(9090));
    assert_eq!(loaded.proxy_host, None);
    assert_eq!(loaded.proxy_cache_on_disk, None);
}

/// Rows of keys this build has no field for, as the tool-turn temperature
/// cap's were, are passed over, and every other setting loads.
#[tokio::test]
async fn the_rows_of_the_deleted_temperature_cap_are_ignored() {
    let pool = crate::setup_test_database().await.unwrap();
    let repo = SqliteSettingsRepository::new(pool.clone());
    for (key, value) in [
        ("agentic_sampling", "false"),
        ("tool_call_floor", "true"),
        ("proxy_port", "9090"),
        ("trust_client_sampling", "true"),
    ] {
        sqlx::query("INSERT INTO settings_kv (key, value, updated_at) VALUES (?, ?, '')")
            .bind(key)
            .bind(value)
            .execute(&pool)
            .await
            .unwrap();
    }

    let loaded = repo.load().await.expect("the old rows do not stop a load");
    assert_eq!(
        loaded,
        Settings {
            proxy_port: Some(9090),
            trust_client_sampling: Some(true),
            ..Settings::default()
        }
    );
}

/// A serve row holding keys this build's serve settings have no field for,
/// as a `/mcp` switch or a list of MCP servers, still reads: the whole
/// settings load does not fail on either.
#[tokio::test]
async fn a_serve_row_an_older_build_wrote_still_reads() {
    for older in [
        r#"{"allowMcp":true,"relay":null,"discovery":true}"#,
        r#"{"mcpServers":["tavily"],"relay":null,"discovery":true}"#,
    ] {
        let pool = crate::setup_test_database().await.unwrap();
        let repo = SqliteSettingsRepository::new(pool.clone());
        sqlx::query(
            "INSERT INTO settings_kv (key, value, updated_at) VALUES ('remote_serve', ?, '')",
        )
        .bind(older)
        .execute(&pool)
        .await
        .unwrap();

        let serve = repo.load().await.expect("an older serve row still loads");
        let serve = serve.remote_serve.expect("and is read as a serve row");
        assert!(serve.discovery && serve.relay.is_none(), "{older}");
    }
}
