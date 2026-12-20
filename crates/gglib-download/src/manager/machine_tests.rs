//! A machine for the manager's tests over real files: a Hub that serves
//! bytes, a library kept in memory, and the models directory the two meet
//! in.
//!
//! What a repository holds is fixed as a [`Machine`] is made. A test moves
//! the repository on by making another over the same [`Disk`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex as StdMutex;

use gglib_core::domain::{Model, ModelFile};
use gglib_core::download::FinishedDownload;
use gglib_core::ports::huggingface::fake_hub::{FakeHub, served_file};
use gglib_core::ports::{
    DownloadManagerConfig, FirstBytesParser, GgufParserPort, ModelRepository, NoopEmitter,
    ServedFilesPort, ServedModel,
};
use gglib_core::services::ModelRegistrar;
use gglib_core::services::memory_library_fixture::MemoryLibrary;
use tokio::io::AsyncWriteExt;

use super::test_support::{Started, start_next};
use super::*;

/// The repository every model here is from.
pub(super) const REPO: &str = "owner/zeta-GGUF";

/// What outlives a [`Machine`]: the library and the models directory.
pub(super) struct Disk {
    pub(super) library: Arc<MemoryLibrary>,
    pub(super) models: tempfile::TempDir,
}

impl Disk {
    pub(super) fn new() -> Self {
        gglib_core::paths::isolate_data_root();
        Self {
            library: Arc::new(MemoryLibrary::default()),
            models: tempfile::tempdir().expect("a models directory"),
        }
    }

    /// `path` in [`REPO`]'s folder.
    pub(super) fn path(&self, path: &str) -> PathBuf {
        self.models.path().join("owner_zeta-GGUF").join(path)
    }

    pub(super) fn write(&self, path: &str, bytes: &str) {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// What the file at `path` holds; `None` when there is none.
    pub(super) fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.path(path)).ok()
    }

    /// Every file under the models directory, by its path there, with parts
    /// named by what they are parts of.
    pub(super) fn files(&self) -> Vec<String> {
        fn walk(folder: &Path, root: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, root, found);
                } else {
                    let name = path.strip_prefix(root).unwrap().to_string_lossy();
                    found.push(name.replace('\\', "/"));
                }
            }
        }
        let mut found = Vec::new();
        walk(self.models.path(), self.models.path(), &mut found);
        found.sort();
        found
    }

    pub(super) fn model(&self, id: i64) -> Model {
        let models = self.library.models();
        models.into_iter().find(|m| m.id == id).expect("the model")
    }

    /// Model `id`'s records, as path and SHA-256.
    pub(super) fn records(&self, id: i64) -> Vec<(String, String)> {
        self.library
            .records()
            .into_iter()
            .filter(|record| record.model_id == id)
            .map(|record: ModelFile| (record.file_path, record.sha256))
            .collect()
    }

    /// Store `model` as it is now.
    pub(super) async fn edit(&self, id: i64, edit: impl FnOnce(&mut Model)) {
        let mut model = self.model(id);
        edit(&mut model);
        self.library.update(&model).await.unwrap();
    }
}

/// The files a server gives, by repository and path, and those it fails.
#[derive(Default)]
struct Shelf {
    files: HashMap<String, Vec<u8>>,
    failing: HashSet<String>,
    asked: Vec<String>,
}

/// A download manager over a Hub whose files are as it was made with.
pub(super) struct Machine {
    pub(super) manager: Arc<DownloadManagerImpl>,
    pub(super) hub: Arc<FakeHub>,
    shelf: Arc<StdMutex<Shelf>>,
}

impl Machine {
    /// Over `disk`, with [`REPO`] holding `files`.
    pub(super) async fn new(disk: &Disk, files: &[(&str, &str)]) -> Self {
        Self::with(
            disk,
            &[(REPO, files)],
            Arc::new(FirstBytesParser),
            |config| config,
        )
        .await
    }

    /// Over `disk`, with `repos` each holding its files, the heads read by
    /// `parser`, and the manager's configuration as `configure` leaves it.
    pub(super) async fn with(
        disk: &Disk,
        repos: &[(&str, &[(&str, &str)])],
        parser: Arc<dyn GgufParserPort>,
        configure: impl FnOnce(DownloadManagerConfig) -> DownloadManagerConfig,
    ) -> Self {
        let shelf = Arc::new(StdMutex::new(Shelf::default()));
        let mut hub = FakeHub::default().served_under(&serve(Arc::clone(&shelf)).await);
        for (repo, files) in repos {
            let held = files
                .iter()
                .map(|(path, bytes)| served_file(path, bytes.as_bytes()))
                .collect();
            hub = hub.with_repo(repo, held);
            for (path, bytes) in *files {
                hub = hub.with_head(path, bytes.as_bytes());
                shelf
                    .lock()
                    .unwrap()
                    .files
                    .insert(format!("{repo}/{path}"), bytes.as_bytes().to_vec());
            }
        }
        let hub = Arc::new(hub);
        let library = Arc::clone(&disk.library);
        let registrar = ModelRegistrar::new(library.clone(), Arc::clone(&parser), library);
        let config = configure(DownloadManagerConfig {
            models_directory: Some(disk.models.path().to_path_buf()),
            ..DownloadManagerConfig::default()
        });
        let manager = Arc::new(DownloadManagerImpl::new(
            Arc::new(registrar),
            Arc::clone(&hub) as _,
            Arc::new(NoopEmitter::new()),
            config,
            parser,
        ));
        Self {
            manager,
            hub,
            shelf,
        }
    }

    /// Fail every fetch of `path` from [`REPO`].
    pub(super) fn fail(&self, path: &str) {
        let path = format!("{REPO}/{path}");
        self.shelf.lock().unwrap().failing.insert(path);
    }

    /// Serve `path` again.
    pub(super) fn mend(&self) {
        self.shelf.lock().unwrap().failing.clear();
    }

    /// The files whose bytes were asked for, by repository and path, oldest
    /// first; asked again from here on.
    pub(super) fn fetched(&self) -> Vec<String> {
        std::mem::take(&mut self.shelf.lock().unwrap().asked)
    }

    /// Say model `name` is served and uses `path`.
    pub(super) fn serving(&self, name: &str, path: PathBuf) {
        self.manager
            .bind_served_files(Arc::new(Serving(path, name.to_owned())));
    }

    /// Download the variant `label` to its end.
    pub(super) async fn download(&self, label: &str) -> DownloadOutcome {
        let queued = Arc::clone(&self.manager)
            .queue_smart(REPO.to_owned(), Some(label.to_owned()), None)
            .await
            .expect("the download is queued");
        self.ended(&queued).await
    }

    /// Bring model `id` up to date, to the download's end.
    pub(super) async fn upgrade(&self, id: i64) -> DownloadOutcome {
        let queued = self.try_upgrade(id).await.expect("the update is queued");
        self.ended(&queued).await
    }

    /// Ask for an update of model `id`.
    pub(super) async fn try_upgrade(&self, id: i64) -> Result<DownloadId, DownloadError> {
        Arc::clone(&self.manager).queue_upgrade(id).await
    }

    /// Queue the variant `label` and leave it waiting.
    pub(super) async fn queue(&self, label: &str) {
        self.manager
            .queue_download_smart(REPO, Some(label.to_owned()), None)
            .await
            .expect("the download is queued");
    }

    /// Bring the next file of the queue to the disk, as the runner does, and
    /// hand what came of it to [`Self::finish`].
    pub(super) async fn fetch_next(&self) -> Fetched {
        let started = start_next(&self.manager).await;
        let (progress_tx, _) = watch::channel(ProgressUpdate::default());
        let cancel = started.cancel.clone();
        let result = self.manager.fetch(&started.item, cancel, progress_tx).await;
        Fetched { started, result }
    }

    /// Finalize `fetched`, as the runner does.
    pub(super) async fn finish(&self, fetched: Fetched) {
        let Fetched { started, result } = fetched;
        self.manager
            .finalize_job(&started.item, started.lease, result)
            .await;
    }

    /// How the download `id` ends.
    pub(super) async fn ended(&self, id: &DownloadId) -> DownloadOutcome {
        let ended = async {
            loop {
                let snapshot = self.manager.get_queue_snapshot().await.unwrap();
                let mut finished = snapshot.finished.into_iter();
                let this = |ended: &FinishedDownload| ended.id == id.to_string();
                if let Some(ended) = finished.find(this) {
                    return ended.outcome;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(20), ended)
            .await
            .expect("the download ends")
    }
}

/// A file the worker is done with, its download not told yet.
pub(super) struct Fetched {
    pub(super) started: Started,
    pub(super) result: Result<CompletedJob, DownloadError>,
}

/// The message a download completed with.
pub(super) fn completed(outcome: DownloadOutcome) -> String {
    match outcome {
        DownloadOutcome::Completed { message } => message.expect("a message"),
        other => panic!("not completed: {other:?}"),
    }
}

/// What a download failed with.
pub(super) fn failed(outcome: DownloadOutcome) -> String {
    match outcome {
        DownloadOutcome::Failed { error } => error,
        other => panic!("not failed: {other:?}"),
    }
}

/// Says the file at its path is used by the model it names, and no other.
struct Serving(PathBuf, String);

#[async_trait]
impl ServedFilesPort for Serving {
    async fn served_model_using(&self, path: &Path) -> Option<ServedModel> {
        (path == self.0).then(|| ServedModel {
            name: self.1.clone(),
            port: 9000,
        })
    }
}

/// Serve `shelf` on a loopback port for as long as the test runs, and answer
/// the address of its root.
async fn serve(shelf: Arc<StdMutex<Shelf>>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((request, mut stream)) = gglib_test_http::accept(&listener).await {
            let answer = answer(&shelf, &request);
            let _ = stream.write_all(&answer).await;
            let _ = stream.shutdown().await;
        }
    });
    root
}

/// The answer to `request` for `/<owner>/<name>/resolve/<commit>/<path>`.
fn answer(shelf: &StdMutex<Shelf>, request: &gglib_test_http::Request) -> Vec<u8> {
    let target = request.path.split('?').next().unwrap_or_default();
    let (repo, rest) = target.split_once("/resolve/").unwrap_or((target, ""));
    let path = rest.split_once('/').map_or("", |(_commit, path)| path);
    let name = format!("{}/{path}", repo.trim_start_matches('/'));

    let (found, fails) = {
        let mut shelf = shelf.lock().unwrap();
        shelf.asked.push(name.clone());
        (
            shelf.files.get(&name).cloned(),
            shelf.failing.contains(&name),
        )
    };
    let (status, body) = match found {
        _ if fails => ("500 Failing", Vec::new()),
        Some(body) => ("200 OK", body),
        None => ("404 Not Found", Vec::new()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    [head.into_bytes(), body].concat()
}
