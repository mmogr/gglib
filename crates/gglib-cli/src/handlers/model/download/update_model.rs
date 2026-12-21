//! `gglib model upgrade`.
//!
//! Brings a model's files to what its repository holds now. What differs on
//! the Hub is the check `check-updates` prints ([`ModelOps::check_update`]);
//! the download is the daemon's, which compares the files on disk too, and is
//! watched here to its end as any queued one is. What stays here is what only
//! a terminal has: the files that differ, the prompt, and the watching.
//!
//! [`ModelOps::check_update`]: gglib_app_services::ModelOps::check_update

use std::sync::Arc;

use anyhow::Result;

use crate::bootstrap::CliContext;
use crate::daemon_client;
use crate::handlers::model::resolver;
use crate::presentation::status_line::hub_wait_notice;
use crate::utils::input::{self, Unasked};

use super::remote;

/// Execute the upgrade command.
///
/// `yes` skips the confirmation asked when files differ. Ctrl-C while the
/// download is watched detaches, and the daemon keeps downloading.
pub(crate) async fn execute(ctx: &CliContext, identifier: &str, yes: bool) -> Result<()> {
    let model = resolver::resolve_model_identifier(ctx, identifier).await?;

    // What it is built with, and why, is `one_shot_model_ops`'s to say.
    let ops = crate::handlers::model::one_shot_model_ops(ctx);

    // Asked first, so the Hub is not asked about an upgrade that would be
    // refused, and nobody is asked to confirm one.
    ops.refuse_if_served(&model).await?;

    println!("Upgrading model {} (ID: {})...", model.name, model.id);
    if let Some(repo) = model.hf_repo_id.as_deref() {
        println!("  Repository: {repo}");
    }
    if let Some(quant) = model.quant_label() {
        println!("  Quantization: {quant}");
    }

    let check = ops.check_update(model.id).await?;
    println!("  {}", check.line);
    if check.up_to_date {
        println!("Checking the files on disk against Hugging Face.");
    } else {
        for line in super::check_updates::file_lines(&check) {
            println!("{line}");
        }
        if !yes && !confirmed()? {
            println!("Upgrade cancelled.");
            return Ok(());
        }
    }

    let handle = daemon_client::ensure_daemon().await?;
    // The daemon answers an upgrade the Hub's rate limit refused at once;
    // this command waits it out on its status line and asks again.
    let waiting = hub_wait_notice(Arc::clone(&ctx.console));
    let queue = handle.queue_upgrade(model.id, &waiting);
    remote::monitor(&handle, Arc::clone(&ctx.console), queue).await
}

/// Say what an upgrade of files that differ does, and ask whether to go on.
fn confirmed() -> Result<bool> {
    println!();
    println!("This will:");
    println!("  • Download the files that differ, are missing or are damaged");
    println!("  • Replace the old files only once every new one is in and checked");
    println!("  • Delete the model's old files that no model uses any more");
    println!();
    let refused = input::nobody_to_ask("the model was not upgraded", "--yes to upgrade it");
    input::yes_no("Proceed?", false, Unasked::Refuse(refused))
}

#[cfg(test)]
#[path = "update_model_tests.rs"]
mod tests;
