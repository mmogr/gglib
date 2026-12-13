//! How [`download_file`] fetches one file and counts it.

use std::sync::Mutex;

use super::native::tests::{Reply, TestServer, body_of};
use super::*;

type Seen = Arc<Mutex<Vec<FileProgress>>>;

/// The gate the plans keep the Hub's rate limit in: never closed here.
static GATE: std::sync::LazyLock<HubGate> = std::sync::LazyLock::new(HubGate::new);

/// An address nothing is fetched from.
const NO_URL: &str = "http://unused.invalid/model.gguf";

/// A plan for `model.gguf` in `dir`, and everything it reports.
fn plan(dir: &Path, expected_size: Option<u64>) -> (DownloadPlan<'_>, Seen) {
    let seen = Seen::default();
    let sink = Arc::clone(&seen);
    let plan = DownloadPlan {
        repo_id: "owner/repo",
        revision: "main",
        destination: dir,
        file: "model.gguf",
        token: None,
        force: false,
        progress: Some(Arc::new(move |p| sink.lock().unwrap().push(p))),
        notice: None,
        expected_size,
        cancel: None,
        gate: &GATE,
        connections: 1,
    };
    (plan, seen)
}

const fn progress(bytes: u64, wire: u64, size: u64) -> FileProgress {
    FileProgress {
        bytes,
        wire,
        size: Some(size),
    }
}

/// A file found on disk is reported complete at its length, and none of
/// it as received: nothing came off the network.
#[tokio::test]
async fn a_file_already_on_disk_is_complete_with_nothing_received() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("model.gguf"), [0_u8; 640]).unwrap();
    let (plan, seen) = plan(dir.path(), None);

    download_file(&plan, NO_URL)
        .await
        .expect("nothing to fetch");

    assert_eq!(*seen.lock().unwrap(), [progress(640, 0, 640)]);
}

/// A forced fetch that dies part-way leaves the file it was replacing
/// where it was: the new bytes go beside it until they are complete.
#[tokio::test]
async fn a_forced_fetch_that_fails_keeps_the_old_file() {
    let server = TestServer::start(vec![
        Reply::Truncated {
            body: body_of(4096),
            limit: 1000,
        },
        Reply::Status(503),
    ])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("model.gguf");
    std::fs::write(&dest, [7_u8; 640]).unwrap();
    let (mut plan, _) = plan(dir.path(), Some(4096));
    plan.force = true;

    download_file(&plan, &server.url())
        .await
        .expect_err("the transfer was cut short");

    assert_eq!(std::fs::read(&dest).unwrap(), [7_u8; 640]);
}

/// A forced fetch starts from nothing: a partial left by an earlier attempt
/// is not resumed onto.
#[tokio::test]
async fn a_forced_fetch_does_not_resume_an_old_partial() {
    let body = body_of(4096);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: None,
    }])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("model.gguf");
    std::fs::write(&dest, [7_u8; 640]).unwrap();
    std::fs::write(dir.path().join("model.gguf.part"), [9_u8; 100]).unwrap();
    let (mut plan, _) = plan(dir.path(), Some(4096));
    plan.force = true;

    download_file(&plan, &server.url())
        .await
        .expect("the native transport fetched it");

    assert_eq!(std::fs::read(&dest).unwrap(), body);
}

/// A plan's connections reach the native transport: with seven, a file
/// with more than the least left is asked for in bounded ranges; with one,
/// in one open-ended request.
#[tokio::test]
async fn a_plans_connections_reach_the_native_transport() {
    use super::hub_pair::{HubPair, Options};

    // The least left for ranges is 32 MiB, so a file just past it.
    let body = body_of(33 << 20);
    let pair = HubPair::start(body.clone(), Options::default()).await;
    let dir = tempfile::tempdir().expect("tempdir");
    let (mut seven, _) = plan(dir.path(), Some(body.len() as u64));
    seven.connections = 7;

    download_file(&seven, &pair.resolve_url())
        .await
        .expect("the file arrives");

    assert_eq!(std::fs::read(dir.path().join("model.gguf")).unwrap(), body);
    let ranges = pair.cdn_ranges();
    assert_eq!(ranges.len(), 5, "{ranges:?}");
    assert!(
        ranges
            .iter()
            .all(|range| range.as_deref().is_some_and(|range| !range.ends_with('-'))),
        "{ranges:?}"
    );

    let pair = HubPair::start(body.clone(), Options::default()).await;
    let dir = tempfile::tempdir().expect("tempdir");
    let (mut one, _) = plan(dir.path(), Some(body.len() as u64));
    one.connections = 1;

    download_file(&one, &pair.resolve_url())
        .await
        .expect("the file arrives");

    assert_eq!(std::fs::read(dir.path().join("model.gguf")).unwrap(), body);
    assert_eq!(pair.cdn_ranges(), [None]);
}
