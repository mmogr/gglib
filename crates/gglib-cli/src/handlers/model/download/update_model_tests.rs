//! `gglib model upgrade` against a stand-in Hub and a stand-in daemon: what
//! it asks of each, and how it ends.

use std::collections::VecDeque;
use std::io::Write as _;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use gglib_core::domain::ModelRecords;
use gglib_core::download::{DownloadOutcome, QueueSnapshot};
use gglib_core::ports::AskedDownloads;
use gglib_core::ports::huggingface::fake_hub::FakeHub;
use gglib_core::services::{AppCore, update_check_fixture as fixture};
use gglib_test_http::blocking;

use super::super::monitor::tests::{COMPLETED, MINE, MINE_ID, ended, failed, running, snapshot};
use super::*;
use crate::daemon_client::STAND_IN_PORT;
use crate::handlers::model::test_library::run;

/// Every request a stand-in daemon was sent but its health probe, by its
/// first line.
type Asked = Arc<Mutex<Vec<String>>>;

/// A daemon on a loopback port that answers its health probe as a gglib
/// daemon does, an upgrade with the download of [`MINE`], and each read of
/// the download queue with the next of `queue`.
fn stand_in_daemon(queue: Vec<QueueSnapshot>) -> (u16, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("its address").port();
    let asked = Asked::default();
    let seen = Arc::clone(&asked);
    let health = serde_json::json!({
        "service": "gglib-daemon",
        "fingerprint": gglib_build_info::FINGERPRINT,
    });
    std::thread::spawn(move || {
        let mut queue = VecDeque::from(queue);
        loop {
            let Ok(Ok((request, mut stream))) =
                blocking::incoming(&listener).map(blocking::Incoming::request)
            else {
                continue;
            };
            let line = request.line().to_owned();
            let reply = if line.starts_with("GET /health ") {
                health.to_string()
            } else if line.starts_with("POST ") {
                seen.lock().unwrap().push(line);
                serde_json::json!({ "id": MINE_ID }).to_string()
            } else {
                seen.lock().unwrap().push(line);
                let next = queue.pop_front().expect("a read past the download's end");
                serde_json::to_string(&next).unwrap()
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    (port, asked)
}

/// A context whose library holds the fixture's model, with its records as
/// they were downloaded, over a Hub that has changed one of its files
/// (`changed`) or none.
async fn context(dir: &std::path::Path, changed: bool) -> (CliContext, String) {
    let mut ctx = crate::bootstrap::test_context(dir).await;
    let pool = gglib_db::setup_test_database().await.expect("a database");
    let repos = gglib_db::CoreFactory::build_repos(pool);
    let hub = fixture::hub();
    let mut files = fixture::new_records();
    if !changed {
        for file in &mut files {
            let listed = hub.repos[0].file(&file.file_path).expect("the file");
            file.sha256 = listed.sha256.clone().expect("its digest");
        }
    }
    let records = ModelRecords {
        files,
        ..ModelRecords::default()
    };
    let stored = repos
        .models
        .store(&fixture::model(dir), None, Some(&records))
        .await
        .expect("the model");
    let hub: Arc<FakeHub> = Arc::new(hub);
    ctx.app = Arc::new(AppCore::new(
        repos,
        hub,
        Arc::new(AskedDownloads::default()),
    ));
    (ctx, stored.id.to_string())
}

const QUEUE: &str = "GET /api/models/downloads/queue HTTP/1.1";

/// A model the Hub has nothing new for is upgraded all the same, with no
/// question: the daemon checks its files on disk. The command reads the
/// queue until the download the daemon answered has ended.
#[tokio::test]
async fn an_up_to_date_model_is_sent_to_the_daemon_unasked() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, id) = context(dir.path(), false).await;
    let (port, asked) = stand_in_daemon(vec![
        snapshot(Some(running(MINE)), vec![], vec![]),
        snapshot(None, vec![], vec![ended(MINE, COMPLETED)]),
    ]);

    let argv = ["gglib", "model", "upgrade", id.as_str()];
    let result = STAND_IN_PORT.scope(port, run(&ctx, &argv)).await;

    assert!(result.is_ok(), "{result:?}");
    let upgrade = format!("POST /api/models/{id}/upgrade HTTP/1.1");
    assert_eq!(*asked.lock().unwrap(), [upgrade.as_str(), QUEUE, QUEUE]);
}

/// Files that differ are asked about. With nobody to ask, the command says
/// what would answer it and asks nothing of the daemon; with `--yes` it goes
/// on, and fails as its download does.
#[tokio::test]
async fn files_that_differ_are_asked_about_unless_yes_is_given() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, id) = context(dir.path(), true).await;
    let no_route = ended(MINE, failed("Network error: no route"));
    let (port, asked) = stand_in_daemon(vec![snapshot(None, vec![], vec![no_route])]);

    let argv = ["gglib", "model", "upgrade", id.as_str()];
    let unasked = STAND_IN_PORT.scope(port, run(&ctx, &argv)).await;
    let unasked = unasked.unwrap_err().to_string();
    assert!(unasked.contains("--yes to upgrade it"), "{unasked}");
    assert!(asked.lock().unwrap().is_empty());

    let argv = ["gglib", "model", "upgrade", id.as_str(), "--yes"];
    let result = STAND_IN_PORT.scope(port, run(&ctx, &argv)).await;
    assert_eq!(
        result.unwrap_err().to_string(),
        "owner/mine:Q8_0: download failed: Network error: no route"
    );
    assert_eq!(asked.lock().unwrap().len(), 2);
}

/// How a download that was cancelled ends the command is the monitor's to
/// say, as for any download.
#[tokio::test]
async fn a_cancelled_upgrade_is_a_failed_command() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, id) = context(dir.path(), false).await;
    let cancelled = ended(MINE, DownloadOutcome::Cancelled);
    let (port, _) = stand_in_daemon(vec![snapshot(None, vec![], vec![cancelled])]);

    let argv = ["gglib", "model", "upgrade", id.as_str()];
    let result = STAND_IN_PORT.scope(port, run(&ctx, &argv)).await;

    assert!(result.unwrap_err().to_string().contains("cancelled"));
}
