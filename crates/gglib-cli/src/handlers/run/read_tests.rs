//! What `gglib run wrap-up` says of the run it was answered with: what
//! cancel says of a run that has ended, its own action for one that goes
//! on, and a refusal in fixed words for one that cannot be wrapped up. And
//! what it asks the daemon, against a stand-in for it.

use std::io::Write as _;
use std::net::TcpListener;

use gglib_core::domain::runs::{RunFrames, RunInfo, RunKind, RunStatus};
use gglib_test_http::blocking;

use super::{wrap_up, wrap_up_said};
use crate::daemon_client::STAND_IN_PORT;
use crate::handlers::agent_chat::turn::turn_stand_in::{Answer, Taken, handle, stand_in};

fn run(status: RunStatus, can_wrap_up: bool) -> RunInfo {
    RunInfo {
        id: "r1".to_owned(),
        kind: RunKind::Agent,
        status,
        model: None,
        device: None,
        created_at_ms: 1,
        finished_at_ms: None,
        conversation_id: None,
        last_seq: 0,
        error: None,
        frames: RunFrames::Agent,
        can_wrap_up,
    }
}

#[test]
fn a_run_that_goes_on_is_said_to_be_asked() {
    assert_eq!(
        wrap_up_said("r1", &run(RunStatus::InProgress, true)).unwrap(),
        "  Asked r1 to wrap up its thinking; it is ended if the model is thinking now."
    );
}

#[test]
fn an_ended_run_is_said_to_have_ended_as_cancel_says() {
    assert_eq!(
        wrap_up_said("r1", &run(RunStatus::Completed, true)).unwrap(),
        "  r1 had already ended: completed."
    );
}

#[test]
fn a_run_that_cannot_be_wrapped_up_is_refused_in_fixed_words() {
    let refused = wrap_up_said("r1", &run(RunStatus::InProgress, false)).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "run r1's thinking cannot be wrapped up: its model is not served where a press can reach it"
    );
}

/// A stand-in daemon that answers a wrap-up with the run going on.
fn daemon() -> (u16, Taken) {
    stand_in(Answer::Runs {
        frames: Vec::new(),
        status: RunStatus::Completed,
        error: None,
    })
}

/// The daemon client asks the run's own wrap-up route, a `POST` with no
/// body, and reads the run it is answered with.
#[tokio::test]
async fn the_daemon_client_posts_to_the_runs_wrap_up_route_and_reads_the_run() {
    let (port, taken) = daemon();

    let info = STAND_IN_PORT
        .scope(port, handle().run_wrap_up("run-0123abcd"))
        .await
        .expect("answered");

    assert_eq!(info.id, "run-0123abcd");
    assert_eq!(info.status, RunStatus::InProgress);
    assert!(info.can_wrap_up);
    let taken = taken.lock().unwrap().clone();
    assert_eq!(
        taken,
        vec![(
            "POST /api/runs/run-0123abcd/wrap-up HTTP/1.1".to_owned(),
            String::new()
        )]
    );
    assert!(
        STAND_IN_PORT
            .scope(port, wrap_up(&handle(), "run-0123abcd"))
            .await
            .is_ok()
    );
}

/// A wrap-up the daemon refuses, here a run it does not have, is an error
/// that carries the daemon's own sentence, as a refused cancel is.
#[tokio::test]
async fn a_wrap_up_the_daemon_refuses_is_its_sentence() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("its address").port();
    let daemon = std::thread::spawn(move || {
        let (request, mut stream) = blocking::accept(&listener).expect("the request");
        let reply = r#"{"error":"no run run-gone","code":"not_found"}"#;
        let _ = write!(
            stream,
            "HTTP/1.1 404 Not Found\r\ncontent-type: application/json\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n{reply}",
            reply.len()
        );
        request.line().to_owned()
    });

    let refused = STAND_IN_PORT
        .scope(port, wrap_up(&handle(), "run-gone"))
        .await
        .expect_err("refused");

    assert_eq!(
        daemon.join().expect("the stand-in ran"),
        "POST /api/runs/run-gone/wrap-up HTTP/1.1"
    );
    assert_eq!(
        refused.to_string(),
        "daemon answered 404 Not Found: no run run-gone"
    );
}
