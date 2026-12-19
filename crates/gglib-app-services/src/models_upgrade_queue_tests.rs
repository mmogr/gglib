//! `queue_upgrade`, over a stand-in Hub and the model's records, with a
//! recording download manager in place of the queue.

use std::path::Path;
use std::sync::Mutex;

use gglib_core::ports::huggingface::fake_hub::FakeHub;
use gglib_core::ports::{ModelRuntimePort, NoopEmitter, NoopGgufParser, NoopModelRuntime};
use gglib_core::services::AppCore;

use super::*;
use crate::models::ModelDeps;
use crate::test_support::{MockDownloadManager, RunningRuntime};
use crate::test_support_hf::{RECORDED, UPGRADE_REPO, upgrade_hub, upgrade_library};

/// A library holding one model downloaded from [`UPGRADE_REPO`], over a Hub,
/// whose downloads queue on a manager that keeps what it is asked.
struct Library {
    core: Arc<AppCore>,
    hub: Arc<FakeHub>,
    calls: Arc<Mutex<Vec<String>>>,
    id: i64,
}

/// [`Library`] over `hub`, whose downloads queue on `manager`.
async fn library_over(hub: FakeHub, manager: MockDownloadManager) -> Library {
    let calls = Arc::clone(&manager.calls);
    let hub = Arc::new(hub);
    let path = Path::new("/models/old/zeta.Q8_0.gguf");
    let (core, id) = upgrade_library(&hub, Arc::new(manager), None, path).await;
    Library {
        core,
        hub,
        calls,
        id,
    }
}

/// A library over a Hub on which the model's weights changed.
async fn changed() -> Library {
    library_over(upgrade_hub("newer"), MockDownloadManager::new()).await
}

impl Library {
    /// `ModelOps` over the library that asks `runtime` what is being served.
    fn ops(&self, runtime: Arc<dyn ModelRuntimePort>) -> ModelOps {
        ModelOps::new(ModelDeps {
            core: Arc::clone(&self.core),
            runtime,
            gguf_parser: Arc::new(NoopGgufParser),
            emitter: Arc::new(NoopEmitter::new()),
        })
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn snapshots(&self) -> usize {
        self.hub.snapshots_of(UPGRADE_REPO)
    }
}

/// A model with a changed file has its upgrade queued: its repository,
/// label and id. The answer is the download's ID, at once; the row is
/// rewritten when the download completes, not here.
#[tokio::test]
async fn an_upgrade_is_queued_when_the_check_finds_a_changed_file() {
    let library = changed().await;
    let ops = library.ops(Arc::new(NoopModelRuntime));

    let queued = ops
        .queue_upgrade(library.id)
        .await
        .expect("the upgrade is queued");

    assert_eq!(
        queued,
        UpgradeQueued {
            id: Some(format!("{UPGRADE_REPO}:Q8_0")),
        }
    );
    let id = library.id;
    assert_eq!(
        library.calls(),
        [format!("queue_upgrade {UPGRADE_REPO} Q8_0 {id}")]
    );
    assert_eq!(library.snapshots(), 1);
}

/// An upgrade whose download the Hub's rate limit kept from being chosen is
/// the limit, led by the upgrade.
#[tokio::test]
async fn an_upgrade_the_hubs_limit_refused_to_queue_is_the_limit() {
    use gglib_core::hub_limit::HubBucket;
    use gglib_core::ports::HfPortError;
    use std::time::Duration;

    let limited = gglib_core::download::DownloadError::from_hub(
        HfPortError::RateLimited {
            bucket: HubBucket::Resolvers,
            resets_in: Duration::from_secs(134),
        },
        |_| unreachable!("a rate limit"),
    );
    let library = library_over(
        upgrade_hub("newer"),
        MockDownloadManager {
            queue_refusal: Some(limited),
            ..MockDownloadManager::default()
        },
    )
    .await;
    let ops = library.ops(Arc::new(NoopModelRuntime));

    let refused = ops.queue_upgrade(library.id).await;

    let Err(GuiError::HubLimited {
        bucket,
        retry_after,
        message,
    }) = refused
    else {
        panic!("expected the Hub's rate limit, got {refused:?}");
    };
    assert_eq!(
        (bucket, retry_after, message.as_str()),
        (
            HubBucket::Resolvers,
            Duration::from_secs(134),
            "The upgrade could not be queued: Hugging Face's rate limit lifts in 2:14"
        )
    );
}

/// A model the check finds up to date queues nothing, and the answer has no
/// download to watch.
#[tokio::test]
async fn an_up_to_date_model_queues_nothing() {
    let library = library_over(upgrade_hub(RECORDED), MockDownloadManager::new()).await;
    let ops = library.ops(Arc::new(NoopModelRuntime));

    let queued = ops.queue_upgrade(library.id).await.expect("a check");

    assert_eq!(queued, UpgradeQueued { id: None });
    assert!(library.calls().is_empty(), "{:?}", library.calls());
    assert_eq!(library.snapshots(), 1);
}

/// A model that is being served is refused, as `apply_upgrade` refuses it,
/// before the Hub is asked anything, and nothing is queued.
#[tokio::test]
async fn a_served_model_is_refused_and_nothing_is_queued() {
    let library = changed().await;
    let ops = library.ops(Arc::new(RunningRuntime::new(library.id, 9001)));

    let refused = ops.queue_upgrade(library.id).await.unwrap_err();

    assert!(matches!(refused, GuiError::Conflict(_)), "{refused}");
    assert!(library.calls().is_empty(), "{:?}", library.calls());
    assert_eq!(library.snapshots(), 0);
}

/// A model with no label is refused before the Hub is asked, though its
/// header names a type: `Q8_0` from the header could be a download of
/// `UD-Q8_K_XL`, and an upgrade would fetch other files.
#[tokio::test]
async fn a_model_with_no_label_is_refused_and_its_header_type_is_not_asked_for() {
    let library = changed().await;
    let mut model = crate::helpers::resolve_model(library.core.models(), library.id)
        .await
        .unwrap();
    model.variant_label = None;
    model.file_type = Some(gglib_core::domain::FileType(7));
    library.core.models().update(&model).await.unwrap();
    let ops = library.ops(Arc::new(NoopModelRuntime));

    let refused = ops.queue_upgrade(library.id).await.unwrap_err();

    assert!(
        matches!(&refused, GuiError::ValidationFailed(why) if why.contains("not from HuggingFace")),
        "{refused}"
    );
    assert!(library.calls().is_empty(), "{:?}", library.calls());
    assert_eq!(library.snapshots(), 0);
}
