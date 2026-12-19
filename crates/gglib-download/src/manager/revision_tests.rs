//! Tests that a download is one revision: every file is fetched at the
//! commit the download was resolved at, whatever the repository holds by
//! the time each file's turn comes.

use std::sync::Mutex as StdMutex;

use async_trait::async_trait;
use gglib_core::RepositoryError;
use gglib_core::domain::{Model, NewModel};
use gglib_core::ports::huggingface::fake_hub::{FakeHub, commit_of, served_file};
use gglib_core::ports::{CompletedDownload, NoopEmitter, RegisteredDownload};

use super::test_support::start_next;
use super::*;
use crate::executor::native::tests::{Reply, TestServer};

/// The repository: `owner/repo`, the one `TestServer` answers for.
const REPO: &str = "owner/repo";
const SHARDS: [&str; 2] = [
    "zeta.Q8_0-00001-of-00002.gguf",
    "zeta.Q8_0-00002-of-00002.gguf",
];

/// Keeps each download it is handed.
#[derive(Default)]
struct Kept(StdMutex<Vec<CompletedDownload>>);

#[async_trait]
impl ModelRegistrarPort for Kept {
    async fn register_model(
        &self,
        download: &CompletedDownload,
    ) -> Result<RegisteredDownload, RepositoryError> {
        self.0.lock().unwrap().push(download.clone());
        let new = NewModel::new(
            "zeta".to_string(),
            download.primary_path.clone(),
            None,
            chrono::Utc::now(),
        );
        Ok(RegisteredDownload {
            model: Model::stored(1, &new),
            metadata_refusal: None,
            projector_refusal: None,
            component_refusals: Vec::new(),
        })
    }
}

/// `len` bytes made from `seed`, so two files of one length differ.
fn bytes(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| u8::try_from(i % 251).unwrap() ^ seed)
        .collect()
}

/// A repository of two shards, resolved at its commit, gains a commit that
/// changes the second shard once the first is fetched. Both are fetched at
/// the commit the download was resolved at, and the model is registered at
/// it: one revision, though `main` moved in between. What the repository
/// holds is asked for once in all, the tags the model is registered with
/// included.
#[tokio::test]
async fn a_repository_that_moves_between_two_shards_gives_both_at_its_first_commit() {
    gglib_core::paths::isolate_data_root();
    let commit = commit_of(REPO);
    let (first, second, moved) = (bytes(1, 4000), bytes(2, 3000), bytes(3, 3000));
    let server = TestServer::start(vec![
        Reply::Revisions(vec![
            (commit.clone(), first.clone()),
            ("main".to_owned(), first.clone()),
        ]),
        Reply::Revisions(vec![
            (commit.clone(), second.clone()),
            ("main".to_owned(), moved),
        ]),
    ])
    .await;
    let hub = Arc::new(
        FakeHub::repo(
            REPO,
            vec![
                served_file(SHARDS[0], &first),
                served_file(SHARDS[1], &second),
            ],
        )
        .served_under(server.root()),
    );
    let models = tempfile::tempdir().unwrap();
    let registrar = Arc::new(Kept::default());
    let manager = DownloadManagerImpl::new(
        Arc::clone(&registrar) as _,
        Arc::clone(&hub) as _,
        Arc::new(NoopEmitter::new()),
        DownloadManagerConfig {
            models_directory: Some(models.path().to_path_buf()),
            ..DownloadManagerConfig::default()
        },
        Arc::new(crate::test_hub::ImageHeadParser),
    );
    manager
        .queue_download_smart(REPO, Some("Q8_0".to_string()), None)
        .await
        .unwrap();

    for _ in SHARDS {
        let started = start_next(&manager).await;
        let (progress_tx, _) = watch::channel(ProgressUpdate::default());
        let fetched = manager
            .fetch(&started.item, started.cancel.clone(), progress_tx)
            .await;
        manager
            .finalize_job(&started.item, started.lease, fetched)
            .await;
    }

    let folder = models.path().join("owner_repo");
    assert_eq!(std::fs::read(folder.join(SHARDS[0])).unwrap(), first);
    assert_eq!(
        std::fs::read(folder.join(SHARDS[1])).unwrap(),
        second,
        "the second shard is the resolved commit's, not main's"
    );
    let kept = registrar.0.lock().unwrap().clone();
    assert_eq!(kept.len(), 1, "the model is registered once");
    assert_eq!(kept[0].commit_sha, commit);
    assert_eq!(hub.snapshots_of(REPO), 1, "one request for what it holds");
}
