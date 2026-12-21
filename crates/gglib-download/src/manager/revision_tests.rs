//! Tests that a download is one revision: every file is fetched at the
//! commit the download was resolved at, whatever the repository holds by
//! the time each file's turn comes.

use std::sync::Mutex as StdMutex;

use async_trait::async_trait;
use gglib_core::RepositoryError;
use gglib_core::domain::{Model, NewModel};
use gglib_core::ports::huggingface::fake_hub::{FakeHub, commit_of, served_file, sha256_hex};
use gglib_core::ports::{
    CompletedDownload, NoopEmitter, RegisteredDownload, ServedFilesPort, ServedModel,
};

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
    async fn library(&self) -> Result<Vec<gglib_core::domain::LibraryModel>, RepositoryError> {
        Ok(Vec::new())
    }

    async fn register_model(
        &self,
        download: &CompletedDownload,
        _into: Option<i64>,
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

/// A download onto files already on disk whose bytes are the ones the Hub
/// lists asks for none of them: the weights and the projector are kept as
/// they are, nothing comes off the network, and the model is registered
/// with each file's size and SHA-256.
#[tokio::test]
async fn a_download_onto_matching_files_fetches_nothing_and_registers_them() {
    gglib_core::paths::isolate_data_root();
    let (weights, projector) = (bytes(4, 5000), bytes(5, 700));
    let hub = Arc::new(
        FakeHub::repo(REPO, vec![served_file("zeta.Q8_0.gguf", &weights)])
            .with_projector(REPO, served_file("mmproj-F16.gguf", &projector)),
    );
    let models = tempfile::tempdir().unwrap();
    let folder = models.path().join("owner_repo");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("zeta.Q8_0.gguf"), &weights).unwrap();
    std::fs::write(folder.join("mmproj-F16.gguf"), &projector).unwrap();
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

    let mut received = 0;
    for _ in 0..2 {
        let started = start_next(&manager).await;
        let (progress_tx, progress) = watch::channel(ProgressUpdate::default());
        let fetched = manager
            .fetch(&started.item, started.cancel.clone(), progress_tx)
            .await;
        received += progress.borrow().progress.wire;
        manager
            .finalize_job(&started.item, started.lease, fetched)
            .await;
    }

    assert_eq!(received, 0, "nothing came off the network");
    assert_eq!(
        std::fs::read(folder.join("zeta.Q8_0.gguf")).unwrap(),
        weights
    );
    let kept = registrar.0.lock().unwrap().clone();
    let [download] = kept.as_slice() else {
        panic!("one registration: {kept:?}");
    };
    let recorded: Vec<_> = download
        .hf_file_entries
        .iter()
        .map(|f| (f.path.as_str(), f.size, f.sha256.clone()))
        .collect();
    assert_eq!(
        recorded,
        [
            ("zeta.Q8_0.gguf", 5000, sha256_hex(&weights)),
            ("mmproj-F16.gguf", 700, sha256_hex(&projector)),
        ]
    );
    assert!(download.projector_path.is_some());
}

/// Says the file at its path is used by the model it names, and no other.
struct Serving(std::path::PathBuf, ServedModel);

#[async_trait]
impl ServedFilesPort for Serving {
    async fn served_model_using(&self, path: &std::path::Path) -> Option<ServedModel> {
        (path == self.0).then(|| self.1.clone())
    }
}

/// A file of other bytes on disk, which a model being served uses, is not
/// replaced once the manager has been told what is served: the download
/// fails naming the file, the model and its port, and the file stays.
#[tokio::test]
async fn a_file_a_served_model_uses_is_not_replaced() {
    gglib_core::paths::isolate_data_root();
    let weights = bytes(6, 5000);
    let hub = FakeHub::repo(REPO, vec![served_file("zeta.Q8_0.gguf", &weights)]);
    let models = tempfile::tempdir().unwrap();
    let folder = models.path().join("owner_repo");
    std::fs::create_dir_all(&folder).unwrap();
    let old = bytes(7, 5000);
    std::fs::write(folder.join("zeta.Q8_0.gguf"), &old).unwrap();
    let manager = DownloadManagerImpl::new(
        Arc::new(Kept::default()),
        Arc::new(hub),
        Arc::new(NoopEmitter::new()),
        DownloadManagerConfig {
            models_directory: Some(models.path().to_path_buf()),
            ..DownloadManagerConfig::default()
        },
        Arc::new(crate::test_hub::ImageHeadParser),
    );
    manager.bind_served_files(Arc::new(Serving(
        folder.join("zeta.Q8_0.gguf"),
        ServedModel {
            name: "Zeta".to_owned(),
            port: 9000,
        },
    )));
    manager
        .queue_download_smart(REPO, Some("Q8_0".to_string()), None)
        .await
        .unwrap();

    let started = start_next(&manager).await;
    let (progress_tx, _) = watch::channel(ProgressUpdate::default());
    let refused = manager
        .fetch(&started.item, started.cancel.clone(), progress_tx)
        .await;

    let said = "zeta.Q8_0.gguf is used by model 'Zeta', which is being served on port 9000. \
                Stop its server first.";
    assert!(
        matches!(&refused, Err(e) if e.to_string() == said),
        "{refused:?}"
    );
    assert_eq!(std::fs::read(folder.join("zeta.Q8_0.gguf")).unwrap(), old);
}
