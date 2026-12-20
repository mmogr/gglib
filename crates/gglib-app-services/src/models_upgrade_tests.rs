//! The update check and `apply_upgrade_with`, over a stand-in Hub and the
//! model's records, with a hand-written download in place of the transfer.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gglib_core::domain::NewModel;
use gglib_core::download::{DownloadId, RowFacts, row};
use gglib_core::ports::huggingface::fake_hub::{FakeHub, hub_file};
use gglib_core::ports::{
    AskedDownloads, ModelRuntimePort, NoopEmitter, NoopGgufParser, NoopModelRuntime,
};
use gglib_core::services::{AppCore, FileChangeKind};

use super::*;
use crate::models::ModelDeps;
use crate::test_support::RunningRuntime;
use crate::test_support_hf::{
    RECORDED, UPGRADE_REPO, UPGRADE_WEIGHTS, upgrade_hub, upgrade_library,
};
use crate::types::RemoveModelRequest;

/// Not a token of any account.
const FAKE_TOKEN: &str = "hf_fake_token_for_a_test";

/// A library over `hub` holding one model of [`UPGRADE_REPO`] at
/// `/models/old`, asking the Hub as `token`: the core, operations over it,
/// and the model's id.
async fn library_over(hub: &Arc<FakeHub>, token: Option<&str>) -> (Arc<AppCore>, ModelOps, i64) {
    let path = Path::new("/models/old/zeta.Q8_0.gguf");
    let (core, id) = upgrade_library(hub, Arc::new(AskedDownloads::default()), token, path).await;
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

/// A sink that keeps the id of each row it is handed.
fn recording() -> (RowCallback, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let rows: RowCallback = Arc::new(move |row| sink.lock().unwrap().push(row.id.clone()));
    (rows, seen)
}

/// What a download of `request` fetched: the file at `landed`.
fn fetched(request: CliUpdateRequest, landed: PathBuf) -> CliDownloadResult {
    CliDownloadResult {
        downloaded_paths: vec![landed.clone()],
        primary_path: landed,
        quantization: request.quantization,
        repo_id: request.repo_id,
        commit_sha: "c".repeat(40),
        files: Vec::new(),
    }
}

// ── The check ────────────────────────────────────────────────────────────

/// The check names the file that changed, from one request.
#[tokio::test]
async fn the_check_names_a_changed_file_from_one_request() {
    let hub = changed();
    let (_core, ops, id) = library_over(&hub, None).await;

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
    let (core, ops, _) = library_over(&hub, None).await;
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
    let (_core, ops, id) = library_over(&hub, None).await;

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
    let (_core, ops, id) = library_over(&hub, None).await;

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

// ── The upgrade ──────────────────────────────────────────────────────────

/// The download is given the caller's sink, so a row it hands over reaches
/// the caller, and what it fetched is what the model's row is rewritten to.
#[tokio::test]
async fn the_download_hands_its_row_to_the_callers_sink() {
    let (core, ops, id) = library_over(&changed(), None).await;
    let (rows, seen) = recording();
    let landed = PathBuf::from("/models/new/zeta.Q8_0.gguf");

    let to = landed.clone();
    let download = |request: CliUpdateRequest, rows: Option<RowCallback>| async move {
        let rows = rows.expect("the caller's sink for the row");
        let download = DownloadId::new(request.repo_id.as_str(), Some(&request.quantization));
        rows(&row(&RowFacts::waiting(&download, 1, None, None)));
        Ok(fetched(request, to))
    };
    let outcome = ops
        .apply_upgrade_with(id, Some(rows), download)
        .await
        .expect("an upgrade");

    assert!(outcome.updated);
    assert_eq!(*seen.lock().unwrap(), ["owner/zeta-GGUF:Q8_0"]);
    let model = crate::helpers::resolve_model(core.models(), id)
        .await
        .unwrap();
    assert_eq!(model.file_path, landed);
}

/// A sibling that holds the model's label as a token (`UD-Q8_0`) is not the
/// model: the check reads the model's own file as changed, and the upgrade
/// asks for the model's own label.
#[tokio::test]
async fn a_sibling_holding_the_labels_token_is_not_the_model() {
    let hub = Arc::new(FakeHub::repo(
        UPGRADE_REPO,
        vec![
            hub_file(UPGRADE_WEIGHTS, 1, "newer"),
            hub_file("zeta.UD-Q8_0.gguf", 1, RECORDED),
        ],
    ));
    let (_core, ops, id) = library_over(&hub, None).await;
    let asked = Arc::new(Mutex::new(Vec::new()));

    let check = ops.check_update(id).await.expect("a check");
    let seen = Arc::clone(&asked);
    let download = move |request: CliUpdateRequest, _| {
        seen.lock().unwrap().push(request.quantization.clone());
        let landed = request.model_path.clone();
        std::future::ready(Ok(fetched(request, landed)))
    };
    ops.apply_upgrade_with(id, None, download)
        .await
        .expect("an upgrade");

    assert_eq!(
        (check.changes[0].change, check.changes[0].path.as_str()),
        (FileChangeKind::Changed, UPGRADE_WEIGHTS)
    );
    assert_eq!(check.changes.len(), 1);
    assert_eq!(*asked.lock().unwrap(), ["Q8_0"]);
}

/// A model the check finds up to date is not downloaded.
#[tokio::test]
async fn an_up_to_date_model_is_not_downloaded() {
    let hub = current();
    let (core, ops, id) = library_over(&hub, None).await;
    let (rows, seen) = recording();

    let download = |_, _| -> std::future::Ready<anyhow::Result<CliDownloadResult>> {
        panic!("an up-to-date model was downloaded")
    };
    let outcome = ops
        .apply_upgrade_with(id, Some(rows), download)
        .await
        .expect("a check");

    assert!(!outcome.updated);
    assert_eq!(outcome.file_path, None);
    assert!(seen.lock().unwrap().is_empty());
    let model = crate::helpers::resolve_model(core.models(), id)
        .await
        .unwrap();
    assert_eq!(model.file_path, Path::new("/models/old/zeta.Q8_0.gguf"));
    assert_eq!(hub.snapshots_of(UPGRADE_REPO), 1);
}

/// The download asks the Hub with the core's token: the one the shared
/// bootstrap wired, on whichever surface runs the upgrade.
#[tokio::test]
async fn an_upgrade_downloads_with_the_cores_token() {
    for token in [Some(FAKE_TOKEN), None] {
        let (_core, ops, id) = library_over(&changed(), token).await;
        let asked = Arc::new(Mutex::new(Vec::new()));

        let downloaded = Arc::clone(&asked);
        let download = move |request: CliUpdateRequest, _| {
            downloaded.lock().unwrap().push(request.token.clone());
            let landed = request.model_path.clone();
            std::future::ready(Ok(fetched(request, landed)))
        };
        ops.apply_upgrade_with(id, None, download)
            .await
            .expect("an upgrade");

        assert_eq!(*asked.lock().unwrap(), [token.map(str::to_string)]);
    }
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

/// What a llama-server serving the model has open.
const WEIGHTS: &[u8] = b"the weights a llama-server has open";

/// The model of a library over `hub`, its file on disk in `dir` holding
/// [`WEIGHTS`]: the core, the model's id, and the file.
async fn model_on_disk(hub: &Arc<FakeHub>, dir: &Path) -> (Arc<AppCore>, i64, PathBuf) {
    let weights = dir.join(UPGRADE_WEIGHTS);
    std::fs::write(&weights, WEIGHTS).expect("the file is written");
    let weights = gglib_core::paths::canonical(&weights).expect("its canonical path");
    let (core, id) =
        upgrade_library(hub, Arc::new(AskedDownloads::default()), None, &weights).await;
    (core, id, weights)
}

/// Upgrade `id` through `ops`: how it ended, and whether it downloaded.
/// The download does what a forced one does to the file it replaces: the
/// file is gone before anything is written in its place.
async fn upgrade(ops: &ModelOps, id: i64) -> (Result<UpgradeOutcome, GuiError>, bool) {
    let downloaded = Arc::new(Mutex::new(false));
    let did = Arc::clone(&downloaded);
    let download = move |request: CliUpdateRequest, _| {
        *did.lock().unwrap() = true;
        std::fs::remove_file(&request.model_path).expect("the file it replaces");
        let landed = request.model_path.clone();
        std::future::ready(Ok(fetched(request, landed)))
    };
    let ended = ops.apply_upgrade_with(id, None, download).await;
    let downloaded = *downloaded.lock().unwrap();
    (ended, downloaded)
}

/// A llama-server has the file of the model it serves open. An upgrade of
/// that model is refused before the Hub is asked anything, so the file is
/// still there, as it was, and so is the row; the server is left running.
#[tokio::test]
async fn a_model_being_served_is_refused_before_the_hub_is_asked_and_keeps_its_file() {
    let hub = changed();
    let dir = tempfile::tempdir().unwrap();
    let (core, id, weights) = model_on_disk(&hub, dir.path()).await;
    let runtime = Arc::new(RunningRuntime::new(id, 9001));
    let ops = ops_asking(&core, Arc::clone(&runtime) as Arc<dyn ModelRuntimePort>);

    let (ended, downloaded) = upgrade(&ops, id).await;

    let refused = ended.expect_err("the model is being served");
    assert_eq!(
        refused.to_string(),
        "conflict: Model 'zeta' is being served on port 9001. Stop its server first."
    );
    assert!(!downloaded);
    assert_eq!(hub.snapshots_of(UPGRADE_REPO), 0);
    assert_eq!(std::fs::read(&weights).unwrap(), WEIGHTS);
    let model = crate::helpers::resolve_model(core.models(), id)
        .await
        .unwrap();
    assert_eq!(model.file_path, weights);
    assert!(!runtime.stopped(), "a refused upgrade stopped the server");
}

/// One rule for the two things that take a model from under its server: a
/// removal and an upgrade of a served model are refused in the same words,
/// as the same kind of error.
#[tokio::test]
async fn a_removal_and_an_upgrade_of_a_served_model_are_refused_alike() {
    let dir = tempfile::tempdir().unwrap();
    let (core, id, _) = model_on_disk(&changed(), dir.path()).await;
    let ops = ops_asking(&core, Arc::new(RunningRuntime::new(id, 9001)));

    let (upgrade, _) = upgrade(&ops, id).await;
    let removal = ops.remove(id, RemoveModelRequest::default()).await;

    let (upgrade, removal) = (upgrade.unwrap_err(), removal.unwrap_err());
    assert!(matches!(removal, GuiError::Conflict(_)), "{removal}");
    assert!(matches!(upgrade, GuiError::Conflict(_)), "{upgrade}");
    assert_eq!(upgrade.to_string(), removal.to_string());
}

/// A server is one model's. Another model in the same library is upgraded
/// as it is when nothing is being served: checked, downloaded, and its row
/// rewritten.
#[tokio::test]
async fn a_server_for_one_model_does_not_block_the_upgrade_of_another() {
    let hub = changed();
    let dir = tempfile::tempdir().unwrap();
    let (core, id, weights) = model_on_disk(&hub, dir.path()).await;
    let served = another_model(&core, |_| {}).await;
    let ops = ops_asking(&core, Arc::new(RunningRuntime::new(served, 9001)));

    let (ended, downloaded) = upgrade(&ops, id).await;

    assert!(ended.expect("an upgrade").updated);
    assert!(downloaded);
    assert_eq!(hub.snapshots_of(UPGRADE_REPO), 1);
    assert!(!weights.exists(), "the download left the file it replaces");
}
