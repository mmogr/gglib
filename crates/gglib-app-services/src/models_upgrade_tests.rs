//! The update check, over a stand-in Hub and the model's records.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gglib_core::domain::NewModel;
use gglib_core::ports::huggingface::fake_hub::{FakeHub, hub_file};
use gglib_core::ports::{
    AskedDownloads, ModelRuntimePort, NoopEmitter, NoopGgufParser, NoopModelRuntime,
};
use gglib_core::services::{AppCore, FileChangeKind};

use super::*;
use crate::models::ModelDeps;
use crate::test_support_hf::{
    RECORDED, UPGRADE_REPO, UPGRADE_WEIGHTS, upgrade_hub, upgrade_library,
};

/// A library over `hub` holding one model of [`UPGRADE_REPO`] at
/// `/models/old`: the core, operations over it, and the model's id.
async fn library_over(hub: &Arc<FakeHub>) -> (Arc<AppCore>, ModelOps, i64) {
    let path = Path::new("/models/old/zeta.Q8_0.gguf");
    let (core, id) = upgrade_library(hub, Arc::new(AskedDownloads::default()), path).await;
    let ops = ops_asking(&core, Arc::new(NoopModelRuntime));
    (core, ops, id)
}

/// A Hub on which the model's weights changed.
fn changed() -> Arc<FakeHub> {
    Arc::new(upgrade_hub("newer"))
}

/// A Hub on which the model's weights are as recorded.
fn current() -> Arc<FakeHub> {
    Arc::new(upgrade_hub(RECORDED))
}

/// `ModelOps` over `core` that asks `runtime` what is being served.
fn ops_asking(core: &Arc<AppCore>, runtime: Arc<dyn ModelRuntimePort>) -> ModelOps {
    ModelOps::new(ModelDeps {
        core: Arc::clone(core),
        runtime,
        gguf_parser: Arc::new(NoopGgufParser),
        emitter: Arc::new(NoopEmitter::new()),
    })
}

// ── The check ────────────────────────────────────────────────────────────

/// The check names the file that changed, from one request.
#[tokio::test]
async fn the_check_names_a_changed_file_from_one_request() {
    let hub = changed();
    let (_core, ops, id) = library_over(&hub).await;

    let check = ops.check_update(id).await.expect("a check");

    assert!(!check.up_to_date);
    assert_eq!(check.changes.len(), 1);
    assert_eq!(
        (check.changes[0].change, check.changes[0].path.as_str()),
        (FileChangeKind::Changed, UPGRADE_WEIGHTS)
    );
    assert_eq!(check.line, "1 file changed");
    assert_eq!(hub.snapshots_of(UPGRADE_REPO), 1);
}

/// A model that did not come from the Hub is a conflict in the check's own
/// words, and the Hub is not asked.
#[tokio::test]
async fn a_model_not_from_the_hub_is_a_conflict_and_the_hub_is_not_asked() {
    let hub = current();
    let (core, ops, _) = library_over(&hub).await;
    let local = another_model(&core, |model| {
        model.hf_repo_id = None;
        model.variant_label = None;
    })
    .await;

    let refused = ops.check_update(local).await.unwrap_err();

    assert!(
        matches!(&refused, GuiError::Conflict(why)
            if why == "'other' did not come from HuggingFace, so there is nothing to \
                       compare its files with"),
        "{refused}"
    );
    assert_eq!(hub.snapshots_of(UPGRADE_REPO), 0);
}

/// A label the repository does not have is not found: the answer names it and
/// says nothing on disk changed.
#[tokio::test]
async fn a_label_the_repository_no_longer_has_is_not_found_and_named() {
    let hub = Arc::new(FakeHub::repo(
        UPGRADE_REPO,
        vec![hub_file("zeta.Q4_K_M.gguf", 1, "q4")],
    ));
    let (_core, ops, id) = library_over(&hub).await;

    let refused = ops.check_update(id).await.unwrap_err();

    assert!(
        matches!(&refused, GuiError::Missing(why)
            if why.contains("labelled 'Q8_0' any more") && why.contains("The files on disk are as they were")),
        "{refused}"
    );
}

/// The Hub's rate limit is [`GuiError::HubLimited`], which the routes answer
/// with 429; a model that is not there is not found.
#[tokio::test]
async fn the_hubs_rate_limit_is_hub_limited_and_a_missing_model_not_found() {
    let hub = Arc::new(upgrade_hub(RECORDED).api_limited());
    let (_core, ops, id) = library_over(&hub).await;

    let limited = ops.check_update(id).await.unwrap_err();
    let missing = ops.check_update(id + 100).await.unwrap_err();

    assert!(
        matches!(&limited, GuiError::HubLimited { message, .. }
            if message == "Could not check for updates: Hugging Face's rate limit lifts in 2:14"),
        "{limited:?}"
    );
    assert!(
        matches!(
            &missing,
            GuiError::NotFound {
                entity: "model",
                ..
            }
        ),
        "{missing:?}"
    );
}

/// A sibling that holds the model's label as a token (`UD-Q8_0`) is not the
/// model: the check reads the model's own file as changed.
#[tokio::test]
async fn a_sibling_holding_the_labels_token_is_not_the_model() {
    let hub = Arc::new(FakeHub::repo(
        UPGRADE_REPO,
        vec![
            hub_file(UPGRADE_WEIGHTS, 1, "newer"),
            hub_file("zeta.UD-Q8_0.gguf", 1, RECORDED),
        ],
    ));
    let (_core, ops, id) = library_over(&hub).await;

    let check = ops.check_update(id).await.expect("a check");

    assert_eq!(
        (check.changes[0].change, check.changes[0].path.as_str()),
        (FileChangeKind::Changed, UPGRADE_WEIGHTS)
    );
    assert_eq!(check.changes.len(), 1);
}

/// Another variant of [`UPGRADE_REPO`], as `edit` leaves it.
async fn another_model(core: &AppCore, edit: impl FnOnce(&mut NewModel)) -> i64 {
    let path = PathBuf::from("/models/other/other.gguf");
    let mut model = NewModel::new("other".to_string(), path, Some(8.0), chrono::Utc::now());
    model.hf_repo_id = Some(UPGRADE_REPO.to_string());
    model.variant_label = Some("Q4_K_M".to_string());
    edit(&mut model);
    core.models().add(model).await.expect("a model").id
}
