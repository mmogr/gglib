//! `queue_upgrade`, over a stand-in Hub and the model's records, with a
//! recording download manager in place of the queue.

use std::path::Path;
use std::sync::{Arc, Mutex};

use gglib_core::ports::huggingface::fake_hub::FakeHub;
use gglib_core::ports::{ModelRuntimePort, NoopEmitter, NoopGgufParser, NoopModelRuntime};
use gglib_core::services::AppCore;

use super::*;
use crate::models::ModelDeps;
use crate::test_support::{MockDownloadManager, QUEUED_UPGRADE, RunningRuntime};
use crate::test_support_hf::{RECORDED, UPGRADE_REPO, upgrade_hub, upgrade_library};
use crate::types::RemoveModelRequest;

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
    let (core, id) = upgrade_library(&hub, Arc::new(manager), path).await;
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

/// An upgrade is queued by the model's id, whether or not its repository has
/// anything new: the files on disk are for the download to check. The answer
/// is the download's ID, at once, and the Hub is not asked here.
#[tokio::test]
async fn an_upgrade_is_queued_whatever_the_hub_has() {
    for now in ["newer", RECORDED] {
        let library = library_over(upgrade_hub(now), MockDownloadManager::new()).await;
        let ops = library.ops(Arc::new(NoopModelRuntime));

        let queued = ops
            .queue_upgrade(library.id)
            .await
            .expect("the upgrade is queued");

        assert_eq!(queued.id, QUEUED_UPGRADE);
        let id = library.id;
        assert_eq!(library.calls(), [format!("queue_upgrade {id}")]);
        assert_eq!(library.snapshots(), 0);
    }
}

/// A model that did not come from the Hub is the check's conflict, in its
/// sentence, and nothing is queued.
#[tokio::test]
async fn a_model_not_from_the_hub_is_refused_as_the_check_refuses_it() {
    let library = changed().await;
    let ops = library.ops(Arc::new(NoopModelRuntime));
    let path = Path::new("/models/mine.gguf").to_owned();
    let mine = gglib_core::NewModel::new("mine".to_owned(), path, None, chrono::Utc::now());
    let id = library.core.models().add(mine).await.unwrap().id;

    let upgrade = ops.queue_upgrade(id).await.unwrap_err();
    let check = ops.check_update(id).await.unwrap_err();

    let GuiError::Conflict(said) = &upgrade else {
        panic!("a conflict: {upgrade:?}");
    };
    assert!(
        said.starts_with("'mine' did not come from HuggingFace"),
        "{said}"
    );
    assert_eq!(upgrade.to_string(), check.to_string());
    assert!(library.calls().is_empty(), "{:?}", library.calls());
}

/// A download of the same files already waiting is a conflict that says what
/// to wait for.
#[tokio::test]
async fn an_upgrade_of_a_model_being_downloaded_says_to_wait() {
    let library = library_over(
        upgrade_hub("newer"),
        MockDownloadManager {
            queue_refusal: Some(DownloadError::already_queued("owner/zeta-GGUF:Q8_0")),
            ..MockDownloadManager::default()
        },
    )
    .await;
    let ops = library.ops(Arc::new(NoopModelRuntime));

    let refused = ops.queue_upgrade(library.id).await.unwrap_err();

    assert!(
        matches!(&refused, GuiError::Conflict(said)
            if said == "A download of owner/zeta-GGUF:Q8_0 is already waiting or running. \
                        Upgrade the model once it has ended."),
        "{refused:?}"
    );
}

/// An upgrade whose download the Hub's rate limit kept from being chosen is
/// the limit, led by the upgrade.
#[tokio::test]
async fn an_upgrade_the_hubs_limit_refused_to_queue_is_the_limit() {
    use gglib_core::hub_limit::HubBucket;
    use gglib_core::ports::HfPortError;
    use std::time::Duration;

    let limited = gglib_core::download::DownloadError::from(HfPortError::RateLimited {
        bucket: HubBucket::Resolvers,
        resets_in: Duration::from_secs(134),
    });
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

/// A model that is being served is refused before the Hub is asked anything, and nothing is queued.
#[tokio::test]
async fn a_served_model_is_refused_and_nothing_is_queued() {
    let library = changed().await;
    let ops = library.ops(Arc::new(RunningRuntime::new(library.id, 9001)));

    let refused = ops.queue_upgrade(library.id).await.unwrap_err();

    assert!(matches!(refused, GuiError::Conflict(_)), "{refused}");
    assert!(library.calls().is_empty(), "{:?}", library.calls());
    assert_eq!(library.snapshots(), 0);

    // One rule for the two things that take a model from under its server.
    let request = RemoveModelRequest::default();
    let removal = ops.remove(library.id, request).await.unwrap_err();
    assert_eq!(refused.to_string(), removal.to_string());
}

/// A server is one model's: another is upgraded as it is when nothing is
/// being served.
#[tokio::test]
async fn a_server_for_one_model_does_not_block_the_upgrade_of_another() {
    let library = changed().await;
    let ops = library.ops(Arc::new(RunningRuntime::new(library.id + 1, 9001)));

    ops.queue_upgrade(library.id).await.expect("it is queued");
}
