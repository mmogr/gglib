//! Update model handler.
//!
//! Brings a locally downloaded model's files up to date with its
//! repository. The check is [`ModelOps::check_update`], shared with
//! `check-updates` and the daemon; the download and the row rewrite live in
//! [`ModelOps::apply_upgrade`], which only this CLI calls (the daemon
//! queues its upgrade on the download manager instead). What stays here is
//! what only a terminal has: the files that differ, the prompt, the printed
//! result, and the download board the upgrade's row is drawn on.
//!
//! A model that is being served is refused before any of that, by the rule
//! `apply_upgrade` refuses it by ([`ModelOps::refuse_if_served`]).
//!
//! [`ModelOps::check_update`]: gglib_app_services::ModelOps::check_update
//! [`ModelOps::apply_upgrade`]: gglib_app_services::ModelOps::apply_upgrade
//! [`ModelOps::refuse_if_served`]: gglib_app_services::ModelOps::refuse_if_served

use anyhow::Result;
use gglib_core::services::update_line;

use crate::bootstrap::CliContext;
use crate::handlers::model::resolver;
use crate::utils::input::{self, Unasked};

use super::board::SoloBoard;

/// Execute the update-model command.
///
/// Brings a model's files up to date with its repository. `yes` skips
/// the confirmation prompt; everything else is identical to the GUI path.
pub(crate) async fn execute(ctx: &CliContext, identifier: &str, yes: bool) -> Result<()> {
    let model = resolver::resolve_model_identifier(ctx, identifier).await?;

    // What it is built with, and why, is `one_shot_model_ops`'s to say.
    let ops = crate::handlers::model::one_shot_model_ops(ctx);

    // Asked first, so the Hub is not asked about an upgrade that would be
    // refused, and nobody is asked to confirm one.
    ops.refuse_if_served(&model).await?;

    println!("Updating model {} (ID: {})...", model.name, model.id);
    if let Some(repo) = model.hf_repo_id.as_deref() {
        println!("  Repository: {repo}");
    }
    if let Some(quant) = model.quant_label() {
        println!("  Quantization: {quant}");
    }

    let check = ops.check_update(model.id).await?;
    if check.up_to_date {
        println!("✓ {}", check.line);
        return Ok(());
    }
    println!("  {}", check.line);
    for line in super::check_updates::file_lines(&check) {
        println!("{line}");
    }

    // Confirmation prompt unless --yes answered already: the files that
    // differ are downloaded again and replace the ones on disk.
    if !yes {
        println!();
        println!("This will:");
        println!("  • Download the files that differ again");
        println!("  • Replace each file once its new copy is in, and update the database row");
        println!();
        let refused = input::nobody_to_ask("the model was not upgraded", "--yes to upgrade it");
        if !input::yes_no("Proceed?", false, Unasked::Refuse(refused))? {
            println!("Upgrade cancelled.");
            return Ok(());
        }
    }

    // The upgrade is not on the download queue, so it hands over its own
    // row, and the board draws it as it draws a queued download's, until
    // the upgrade is over.
    let board = SoloBoard::new(std::sync::Arc::clone(&ctx.console));
    let outcome = board
        .during(|rows| ops.apply_upgrade(model.id, Some(rows)))
        .await?;

    if outcome.updated {
        println!("✓ Model updated successfully");
    } else {
        // The files matched the Hub by the time the upgrade checked again.
        println!("✓ {}", update_line(0, 0, 0));
    }

    Ok(())
}
