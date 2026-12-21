//! What the daemon puts right in the database when it starts.
//!
//! These run at daemon start and not when the CLI opens the database: the
//! daemon is the one long-lived process, started once, and each repair is
//! safe only then. A failure is logged and the daemon starts anyway.

use anyhow::Result;
use sqlx::SqlitePool;

/// Run each startup repair once, after the database is open.
pub async fn repair_at_daemon_start(pool: &SqlitePool) {
    // A benchmark run left `running` by a crash is marked failed. Only the
    // daemon can take it that no live process owns such a row.
    if let Err(e) = cleanup_zombie_benchmark_runs(pool).await {
        tracing::warn!("Failed to clean up zombie benchmark runs on startup: {e}");
    }

    // An image no message carries, last stored more than a day ago, is
    // deleted. A newer one may belong to a turn in flight: an image is
    // stored before its message is saved, and by the CLI in its own process.
    match sweep_unlinked_attachments(pool).await {
        Ok(0) => {}
        Ok(swept) => tracing::info!(swept, "deleted old stored images no message carries"),
        Err(e) => tracing::warn!("Failed to delete unlinked images on startup: {e}"),
    }
}

/// Mark any benchmark runs that are stuck in `running` status as `failed`.
///
/// It corrects rows left in an inconsistent state by a prior crash. The CLI
/// never calls it: it cannot tell whether a `running` row belongs to a live
/// daemon session.
async fn cleanup_zombie_benchmark_runs(pool: &SqlitePool) -> Result<()> {
    sqlx::query(
        "UPDATE benchmark_runs \
         SET status = 'failed', error = 'Process terminated unexpectedly' \
         WHERE status = 'running'",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// How long an image no message carries is kept after it was last stored,
/// as the `SQLite` time modifier that reaches back that far.
///
/// An image is stored before the message that carries it is saved, so the
/// image of a turn in flight is unlinked for as long as that turn takes.
/// The daemon's start is no proof that no turn is in flight: the CLI stores
/// an image in its own process and then starts the daemon when none is up,
/// and a daemon may start during any CLI turn. A day outlasts a turn.
const UNLINKED_GRACE: &str = "-1 day";

/// Delete every stored image that no message carries and that was last
/// stored more than a day ago, and answer how many went.
///
/// Called by [`repair_at_daemon_start`] and nowhere else: no CLI command
/// deletes an image.
pub(crate) async fn sweep_unlinked_attachments(pool: &SqlitePool) -> Result<u64> {
    let swept = sqlx::query(
        "DELETE FROM attachments \
         WHERE created_at < datetime('now', ?) \
         AND NOT EXISTS \
         (SELECT 1 FROM message_attachments WHERE attachment_id = attachments.id)",
    )
    .bind(UNLINKED_GRACE)
    .execute(pool)
    .await?;
    Ok(swept.rows_affected())
}

#[cfg(test)]
#[path = "daemon_startup_tests.rs"]
mod daemon_startup_tests;

#[cfg(test)]
#[path = "daemon_startup_sweep_tests.rs"]
mod sweep_tests;
