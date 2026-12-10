//! How [`fetch`] carries one file's count from transport to transport.

use std::future::{Ready, ready};
use std::sync::Mutex;

use super::native::tests::{Reply, TestServer, body_of};
use super::*;

type Seen = Arc<Mutex<Vec<FileProgress>>>;

/// How the stand-in accelerators of these tests end.
type Outcome = Ready<Result<(), PythonBridgeError>>;

/// What a call with no accelerator passes for one.
const NO_ACCELERATOR: Option<fn(RawCallback) -> Outcome> = None;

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

    fetch(&plan, NO_ACCELERATOR, NO_URL)
        .await
        .expect("nothing to fetch");

    assert_eq!(*seen.lock().unwrap(), [progress(640, 0, 640)]);
}

/// The accelerator has written every byte, and the file is complete only
/// once it has returned and the file is in place.
#[tokio::test]
async fn an_accelerated_file_is_complete_at_its_length_on_disk() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("model.gguf");
    let (plan, seen) = plan(dir.path(), Some(640));
    let accelerator = |report: RawCallback| {
        std::fs::write(&dest, [0_u8; 640]).unwrap();
        report(RawProgress::new(640, 600, Some(640)));
        ready(Ok(()))
    };

    fetch(&plan, Some(accelerator), NO_URL)
        .await
        .expect("the accelerator fetched it");

    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen, [progress(639, 600, 640), progress(640, 600, 640)]);
}

/// The accelerator fails part-way and the native transport fetches the file
/// from the start: the bytes on disk start again, and the bytes received
/// carry on from what the accelerator had received.
#[tokio::test]
async fn a_fallback_rewinds_the_bytes_and_continues_the_wire() {
    let body = body_of(4096);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: None,
    }])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let (plan, seen) = plan(dir.path(), Some(4096));
    let accelerator = |report: RawCallback| {
        report(RawProgress::new(800, 1000, None));
        ready(Err(PythonBridgeError::ProcessFailed("gone".to_string())))
    };

    fetch(&plan, Some(accelerator), &server.url())
        .await
        .expect("the native transport fetched it");

    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen[0], progress(800, 1000, 4096));
    assert_eq!(seen[1], progress(0, 1000, 4096), "the one rewind");
    assert_eq!(seen[seen.len() - 1], progress(4096, 5096, 4096));
    assert_eq!(std::fs::read(dir.path().join("model.gguf")).unwrap(), body);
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

    fetch(&plan, NO_ACCELERATOR, &server.url())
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

    fetch(&plan, NO_ACCELERATOR, &server.url())
        .await
        .expect("the native transport fetched it");

    assert_eq!(std::fs::read(&dest).unwrap(), body);
}

/// A forced fetch does not use the accelerator, whose Hub client deletes
/// the old file before its replacement arrives: the native transport
/// fetches it instead.
#[tokio::test]
async fn a_forced_fetch_skips_the_accelerator() {
    let body = body_of(4096);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: None,
    }])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("model.gguf");
    std::fs::write(&dest, [7_u8; 640]).unwrap();
    let (mut plan, _) = plan(dir.path(), Some(4096));
    plan.force = true;
    let ran = std::sync::atomic::AtomicBool::new(false);
    let accelerator = |_: RawCallback| {
        ran.store(true, std::sync::atomic::Ordering::Relaxed);
        ready(Err(PythonBridgeError::Cancelled))
    };

    fetch(&plan, Some(accelerator), &server.url())
        .await
        .expect("the native transport fetched it");

    assert!(!ran.load(std::sync::atomic::Ordering::Relaxed));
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

    fetch(&seven, NO_ACCELERATOR, &pair.resolve_url())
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

    fetch(&one, NO_ACCELERATOR, &pair.resolve_url())
        .await
        .expect("the file arrives");

    assert_eq!(std::fs::read(dir.path().join("model.gguf")).unwrap(), body);
    assert_eq!(pair.cdn_ranges(), [None]);
}
