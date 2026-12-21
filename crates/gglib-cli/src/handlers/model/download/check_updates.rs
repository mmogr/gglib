//! Check updates handler.
//!
//! Checks locally downloaded models for updates. The check is
//! [`ModelOps::check_update`], the one `gglib model upgrade` and the
//! daemon's route make; what is here is which models are asked about, and
//! the words printed: the check's own line, and one line per file that
//! differs.
//!
//! [`ModelOps::check_update`]: gglib_app_services::ModelOps::check_update

use anyhow::Result;
use gglib_app_services::{GuiError, ModelOps};
use gglib_core::services::UpdateCheck;

use crate::bootstrap::CliContext;
use crate::handlers::model::{one_shot_model_ops, resolver};

/// Execute the check-updates command.
///
/// Checks if locally downloaded models have updates available on `HuggingFace`.
pub(crate) async fn execute(ctx: &CliContext, identifier: Option<&str>, all: bool) -> Result<()> {
    let ops = one_shot_model_ops(ctx);
    if all {
        println!("Checking updates for all models...");
        let models = ctx.app.models().list().await?;

        if models.is_empty() {
            println!("No models found in database.");
            return Ok(());
        }

        for model in models {
            if model.hf_repo_id.is_some() {
                check_model_update(&ops, &model).await;
            } else {
                println!(
                    "Model '{}' is not from HuggingFace, skipping update check.",
                    model.name
                );
            }
        }
    } else if let Some(ident) = identifier {
        // clap requires exactly one of the model and `--all`.
        let model = resolver::resolve_model_identifier(ctx, ident).await?;
        if model.hf_repo_id.is_some() {
            check_model_update(&ops, &model).await;
        } else {
            println!(
                "Model '{}' is not from HuggingFace, cannot check for updates.",
                model.name
            );
        }
    }

    Ok(())
}

/// Check one model, and print what was found. The Hub is asked once, with
/// the core's own client.
async fn check_model_update(ops: &ModelOps, model: &gglib_core::domain::Model) {
    println!("Checking updates for: {}", model.name);
    match ops.check_update(model.id).await {
        Ok(check) => {
            for line in check_lines(&check) {
                println!("{line}");
            }
        }
        Err(e) => println!("  ✗ {}", said(&e)),
    }
}

/// What a check prints: its line, and when the model is not up to date,
/// each file that differs under it and the command that updates it.
fn check_lines(check: &UpdateCheck) -> Vec<String> {
    let mut lines = vec![format!("  {}", check.line)];
    if check.up_to_date {
        return lines;
    }
    lines.extend(file_lines(check));
    lines.push(format!(
        "  Use: gglib model upgrade {} to update",
        check.model_id
    ));
    lines
}

/// One line per file a check found differing: how, and its path.
pub(super) fn file_lines(check: &UpdateCheck) -> impl Iterator<Item = String> + '_ {
    check
        .changes
        .iter()
        .map(|file| format!("    {:<8} {}", file.change.word(), file.path))
}

/// A refused check's own sentence: a conflict's without its kind, which the
/// sentence already says.
fn said(refused: &GuiError) -> String {
    match refused {
        GuiError::Conflict(sentence) => sentence.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
#[path = "check_updates_tests.rs"]
mod tests;
