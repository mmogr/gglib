//! Model verification handlers.
//!
//! `gglib model verify`: each file's SHA-256 compared with the one its
//! record holds, and what puts a damaged file right.

use anyhow::Result;
use std::fmt::Write as _;
use std::time::Instant;

use gglib_core::services::{OverallHealth, ShardHealth, ShardHealthReport, VerificationReport};

use super::resolver;
use crate::bootstrap::CliContext;
use crate::presentation::short_sha;

/// Execute the verify command.
///
/// Verifies model integrity by computing each file's SHA-256 and comparing it
/// with the one its record holds, as the Hub listed it.
///
/// `per_shard` prints a line per file as it is hashed. Each file is named by
/// what it is: `Shard i/n`, counted over the weights alone, `Projector`, or
/// `Companion`; the summary adds its file index. It is deliberately not
/// spelled `--verbose`: that id belongs to the global logging flag, and a
/// local one by the same name stops the global from ever reaching this
/// command.
pub(crate) async fn execute_verify(
    ctx: &CliContext,
    identifier: &str,
    per_shard: bool,
) -> Result<()> {
    let verification = ctx.app.verification();

    // Resolve name-or-id to a model record.
    let model = resolver::resolve_model_identifier(ctx, identifier).await?;

    println!("\u{1f50d} Verifying model: {}", model.name);
    println!();

    let start = Instant::now();

    // Start verification
    let (mut progress_rx, handle) = verification
        .verify_model_integrity(model.id)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to start verification: {e}"))?;

    // Process progress updates
    while let Some(progress) = progress_rx.recv().await {
        if per_shard {
            use gglib_core::services::ShardProgress;
            match &progress.shard_progress {
                ShardProgress::Starting => {
                    println!("  {}: Starting verification...", progress.kind.label());
                }
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "display only: a byte count shown in MiB to one decimal"
                )]
                ShardProgress::Hashing {
                    percent,
                    bytes_processed,
                    total_bytes,
                } => {
                    let mib_processed = *bytes_processed as f64 / 1024.0 / 1024.0;
                    let mib_total = *total_bytes as f64 / 1024.0 / 1024.0;
                    println!(
                        "  {}: Hashing... {}% ({:.1} MiB / {:.1} MiB)",
                        progress.kind.label(),
                        percent,
                        mib_processed,
                        mib_total
                    );
                }
                ShardProgress::Completed { health } => {
                    println!("  {}: {}", progress.kind.label(), file_status(health));
                }
            }
        }
    }

    // Wait for completion and get report
    let report = handle
        .await
        .map_err(|e| anyhow::anyhow!("Verification task failed: {e}"))??;

    let elapsed = start.elapsed();

    println!();
    println!("═══════════════════════════════════════════════════════════");
    println!("Verification completed in {:.1}s", elapsed.as_secs_f64());
    println!();
    print!("{}", summary(&report));
    println!("═══════════════════════════════════════════════════════════");

    if fails(&report.overall_health) {
        println!();
        println!(
            "⚠️  Model has integrity issues. Run 'gglib model upgrade {}' to fix.",
            model.name
        );
        std::process::exit(1);
    }

    Ok(())
}

/// Whether `gglib model verify` exits 1 on this verdict: when a file is
/// corrupt or missing.
pub(super) fn fails(health: &OverallHealth) -> bool {
    *health == OverallHealth::Unhealthy
}

/// The report under the run's timing: the verdict's line, with how many
/// files are damaged when any is, then a row per file, a corrupt file's two
/// hashes under it.
pub(super) fn summary(report: &VerificationReport) -> String {
    let mut out = overall_line(&report.overall_health);
    if let Some(damage) = &report.damage {
        out.push_str(" · ");
        out.push_str(damage);
    }
    out.push_str("\n\n");
    for shard in &report.shards {
        out.push_str(&summary_row(shard));
        out.push('\n');
        if let ShardHealth::Corrupt { expected, actual } = &shard.health {
            let _ = writeln!(out, "      Expected: {expected}\n      Actual:   {actual}");
        }
    }
    out
}

/// The verdict's line: `Overall Health: ✗ Unhealthy`.
pub(super) fn overall_line(health: &OverallHealth) -> String {
    let mark = match health {
        OverallHealth::Healthy => "✓",
        OverallHealth::Unhealthy => "✗",
    };
    format!("Overall Health: {mark} {}", health.word())
}

/// A file's row in the summary: `  ✓ Shard 1/2: path (file 0)`.
pub(super) fn summary_row(shard: &ShardHealthReport) -> String {
    format!(
        "  {} {}: {} (file {})",
        file_mark(&shard.health),
        shard.kind.label(),
        shard.file_path,
        shard.index
    )
}

/// The mark a file's health is printed with: ✓ matched, ✗ damaged.
const fn file_mark(health: &ShardHealth) -> &'static str {
    match health {
        ShardHealth::Healthy => "✓",
        ShardHealth::Corrupt { .. } | ShardHealth::Missing => "✗",
    }
}

/// A file's health as `--per-shard` prints it once the file is checked: the
/// mark and the word, and a corrupt file's two hashes, shortened.
pub(super) fn file_status(health: &ShardHealth) -> String {
    let said = format!("{} {}", file_mark(health), health.word());
    match health {
        ShardHealth::Corrupt { expected, actual } => format!(
            "{said} (expected: {}, actual: {})",
            short_sha(expected),
            short_sha(actual)
        ),
        _ => said,
    }
}

#[cfg(test)]
#[path = "verification_tests.rs"]
mod tests;
