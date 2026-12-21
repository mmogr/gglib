//! An upgrade as the daemon is asked for it, and what the CLI reads of the
//! answer.

use std::io::Write as _;
use std::net::TcpListener;

use gglib_core::download::DownloadId;
use gglib_test_http::blocking;

use super::super::{DaemonHandle, STAND_IN_PORT};

/// Answer the one request a stand-in daemon is sent with `status` and
/// `reply`, and hand back that request's first line and body.
fn stand_in(
    status: &'static str,
    reply: &'static str,
) -> (u16, std::thread::JoinHandle<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("its address").port();
    let daemon = std::thread::spawn(move || {
        let (request, mut stream) = blocking::accept(&listener).expect("the request");
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n{reply}",
            reply.len()
        );
        (request.line().to_owned(), request.body_text())
    });
    (port, daemon)
}

fn handle() -> DaemonHandle {
    DaemonHandle {
        client: gglib_proxy::loopback::client(),
        api_key: None,
    }
}

/// An upgrade is a POST to the model's upgrade route with nothing else to
/// say, and its answer is the download to watch.
#[tokio::test]
async fn an_upgrade_is_asked_for_by_the_models_id_and_answers_the_download() {
    let (port, daemon) = stand_in("200 OK", r#"{"id":"owner/repo:Q8_0"}"#);
    let no_notice: gglib_core::hub_limit::LimitNotice = std::sync::Arc::new(|_| {});

    let queued = STAND_IN_PORT
        .scope(port, handle().queue_upgrade(7, &no_notice))
        .await
        .expect("the daemon's answer");

    assert_eq!(queued, DownloadId::new("owner/repo", Some("Q8_0")));
    let (line, sent) = daemon.join().expect("the stand-in ran");
    assert_eq!(line, "POST /api/models/7/upgrade HTTP/1.1");
    assert!(sent.is_empty(), "{sent}");
}

/// An upgrade the daemon refuses is an error in the daemon's words.
#[tokio::test]
async fn a_refused_upgrade_is_an_error_in_the_daemons_words() {
    let reply = r#"{"error":"Stop its server first","status":409}"#;
    let (port, daemon) = stand_in("409 Conflict", reply);
    let no_notice: gglib_core::hub_limit::LimitNotice = std::sync::Arc::new(|_| {});

    let refused = STAND_IN_PORT
        .scope(port, handle().queue_upgrade(7, &no_notice))
        .await
        .unwrap_err();

    assert_eq!(
        refused.to_string(),
        "daemon answered 409 Conflict: Stop its server first"
    );
    daemon.join().expect("the stand-in ran");
}
