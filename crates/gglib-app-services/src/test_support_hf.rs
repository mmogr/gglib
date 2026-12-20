//! The Hub gglib-app-services unit tests list repositories from, and the
//! library the upgrade tests check against it.

use std::path::Path;
use std::sync::Arc;

use chrono::Utc;
use gglib_core::domain::{ModelFileRole, ModelRecords, NewModel, NewModelFile};
use gglib_core::ports::huggingface::fake_hub::{FakeHub, hub_file};
use gglib_core::ports::{DownloadManagerPort, FirstBytesParser, HfClientPort};
use gglib_core::services::AppCore;

/// A Hub holding each of `repos`, each with one `Q4_K_M` variant of
/// 2.49 GB whose head is not held and a projector of 7 bytes.
pub(crate) fn listed_hub(repos: &[&str]) -> FakeHub {
    repos.iter().fold(FakeHub::default(), |hub, repo| {
        hub.with_repo(repo, vec![hub_file("Q4_K_M.gguf", 2_491_000_000, "q-oid")])
            .with_projector(repo, hub_file("mmproj-F16.gguf", 7, "p-oid"))
    })
}

/// The repository the upgrade tests' model came from.
pub(crate) const UPGRADE_REPO: &str = "owner/zeta-GGUF";
/// That model's weights, as its record and the Hub name them.
pub(crate) const UPGRADE_WEIGHTS: &str = "zeta.Q8_0.gguf";
/// The SHA-256 its record holds.
pub(crate) const RECORDED: &str =
    "5f2c9b0e7c6a3d1f8e4b2a9c7d5e3f1a0b8c6d4e2f0a9b7c5d3e1f0a2b4c6d8e";

/// [`UPGRADE_REPO`] on a Hub, its weights at `sha256`: [`RECORDED`] for a
/// model up to date, anything else for one with a changed file. A second
/// variant, `Q4_K_M`, makes the weights' label the `Q8_0` a download
/// stores.
pub(crate) fn upgrade_hub(sha256: &str) -> FakeHub {
    FakeHub::repo(
        UPGRADE_REPO,
        vec![
            hub_file(UPGRADE_WEIGHTS, 1, sha256),
            hub_file("zeta.Q4_K_M.gguf", 1, RECORDED),
        ],
    )
}

/// A library over `hub`, whose downloads queue on `downloads`, asking the
/// Hub as `token`, holding one model downloaded from [`UPGRADE_REPO`] at
/// `Q8_0` and stored at `path`, with the record of its weights at
/// [`RECORDED`]: the core, and the model's id.
pub(crate) async fn upgrade_library(
    hub: &Arc<FakeHub>,
    downloads: Arc<dyn DownloadManagerPort>,
    token: Option<&str>,
    path: &Path,
) -> (Arc<AppCore>, i64) {
    gglib_core::paths::isolate_data_root();
    let pool = gglib_db::setup_test_database().await.expect("a database");
    let repos = gglib_db::CoreFactory::build_repos(pool);
    let models = Arc::clone(&repos.models);
    let hub: Arc<dyn HfClientPort> = Arc::clone(hub) as _;
    let core = AppCore::new(repos, hub, downloads, Arc::new(FirstBytesParser));
    let core = Arc::new(core.with_hf_token(token.map(str::to_owned)));
    let mut model = NewModel::new("zeta".to_owned(), path.to_owned(), Some(8.0), Utc::now());
    model.hf_repo_id = Some(UPGRADE_REPO.to_owned());
    model.variant_label = Some("Q8_0".to_owned());
    let record = NewModelFile {
        file_index: 0,
        file_path: UPGRADE_WEIGHTS.to_owned(),
        role: ModelFileRole::Weights,
        size: 1,
        sha256: RECORDED.to_owned(),
    };
    let records = ModelRecords {
        files: vec![record],
        ..ModelRecords::default()
    };
    let stored = models.store(&model, None, Some(&records)).await;
    let id = stored.expect("a model").id;
    (core, id)
}
