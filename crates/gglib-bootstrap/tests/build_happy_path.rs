mod common;

use std::sync::Arc;

use chrono::Utc;
use gglib_bootstrap::CoreBootstrap;
use gglib_core::NewModel;
use gglib_core::ports::HfClientPort;
use gglib_core::ports::huggingface::fake_hub::FakeHub;
use tempfile::TempDir;

use common::{build_core, minimal_config, noop_emitter};

/// Bootstrapping with valid config must succeed.
#[tokio::test]
async fn build_succeeds_and_db_is_live() {
    let dir = TempDir::new().unwrap();
    let core = build_core(&dir).await;
    assert!(core.repos.models.list().await.is_ok());
}

/// Two independent builds targeting separate directories must not share data.
#[tokio::test]
async fn repos_are_isolated_between_separate_builds() {
    let dir1 = TempDir::new().unwrap();
    let dir2 = TempDir::new().unwrap();

    let build1 = build_core(&dir1).await;
    let model = NewModel::new(
        "IsolationTest".to_string(),
        dir1.path().join("model.gguf"),
        Some(7.0),
        Utc::now(),
    );
    build1.repos.models.insert(&model).await.unwrap();
    assert_eq!(build1.repos.models.list().await.unwrap().len(), 1);

    let build2 = build_core(&dir2).await;
    assert!(build2.repos.models.list().await.unwrap().is_empty());
}

/// `build()` result includes a populated `BuiltCore` — spot-check the downloads Arc.
#[tokio::test]
async fn built_core_downloads_is_present() {
    let dir = TempDir::new().unwrap();
    let core = build_core(&dir).await;
    // Behind an Arc<dyn …>, cloning the Arc is a proxy for "it's there".
    let _downloads = core.downloads.clone();
}

/// The connections the config asks for are the built core's, which an
/// upgrade's download off the queue fetches over.
#[tokio::test]
async fn a_built_core_fetches_upgrades_over_the_configs_connections() {
    let dir = TempDir::new().unwrap();
    let config = gglib_bootstrap::BootstrapConfig {
        download_connections: 7,
        ..minimal_config(&dir)
    };

    let core = CoreBootstrap::build(config, noop_emitter()).await.unwrap();

    assert_eq!(core.app.download_connections(), 7);
}

/// A core built over a caller's Hub holds that Hub, and a live library.
#[tokio::test]
async fn a_core_built_with_a_hub_holds_that_hub() {
    let dir = TempDir::new().unwrap();
    let hub: Arc<dyn HfClientPort> = Arc::new(FakeHub::default());

    let core =
        CoreBootstrap::build_with_hub(minimal_config(&dir), noop_emitter(), Arc::clone(&hub))
            .await
            .expect("a core over a stand-in Hub builds");

    assert!(Arc::ptr_eq(&core.hf_client, &hub));
    assert!(core.repos.models.list().await.unwrap().is_empty());
}

/// The download manager is built with the queue size stored before the
/// start, not the default: a size set in an earlier run holds after a
/// restart.
#[tokio::test]
async fn the_download_manager_starts_with_the_stored_queue_size() {
    let dir = TempDir::new().unwrap();
    let first = build_core(&dir).await;
    let snapshot = first.downloads.get_queue_snapshot().await.unwrap();
    assert_eq!(snapshot.max_size, 10, "nothing stored yet: the default");
    let store = |s: &mut gglib_core::Settings| {
        s.max_download_queue_size = Some(3);
        Ok(())
    };
    first.repos.settings.modify(&store).await.unwrap();
    first.pool.close().await;
    drop(first);

    let second = build_core(&dir).await;

    let snapshot = second.downloads.get_queue_snapshot().await.unwrap();
    assert_eq!(snapshot.max_size, 3);
}
