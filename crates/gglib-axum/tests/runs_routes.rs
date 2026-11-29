//! `/api/runs/*` on the daemon's router, over the real registry.
//!
//! The harness never starts a proxy, so every chat run here fails with
//! `proxy_not_running`, which is itself one of the rules: a run does not
//! start the proxy. The run's life against a proxy is `gglib-app-services`'
//! `runs/chat_tests.rs`.

mod common;

use axum::http::{Method, StatusCode};
use gglib_app_services::{Reservation, RunLog, RunSpec, RunWork};
use gglib_core::CorsConfig;
use gglib_core::contracts::http::MAX_BODY_BYTES;
use gglib_core::contracts::http::daemon::{
    RUNS_PATH, run_cancel_path, run_events_path, run_path, run_wrap_up_path,
};
use gglib_core::domain::runs::{RunInfo, RunKind, RunList, RunStatus};
use gglib_core::ports::{RunScope, RunsPort};
use serde_json::{Value, json};

use common::harness::test_state_and_app;
use common::origin::call;

fn chat() -> Value {
    json!({ "model": "qwen", "messages": [{ "role": "user", "content": "hi" }] })
}

#[tokio::test]
async fn a_put_starts_a_run_and_a_repeat_answers_with_it() {
    let (_, app) = test_state_and_app(CorsConfig::AllowAll).await;

    let (status, body) = call(&app, Method::PUT, &run_path("r-1"), Some(chat())).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let first: RunInfo = serde_json::from_str(&body).unwrap();
    assert_eq!(first.id, "r-1");
    assert_eq!(first.model.as_deref(), Some("qwen"));

    let (status, body) = call(&app, Method::PUT, &run_path("r-1"), Some(chat())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let again: RunInfo = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (again.id, again.created_at_ms),
        ("r-1".into(), first.created_at_ms)
    );
}

#[tokio::test]
async fn a_run_with_no_proxy_running_ends_failed_and_the_stream_says_so() {
    let (_, app) = test_state_and_app(CorsConfig::AllowAll).await;
    call(&app, Method::PUT, &run_path("r-1"), Some(chat())).await;

    let (status, body) = call(&app, Method::GET, &run_events_path("r-1", 0), None).await;

    assert_eq!(status, StatusCode::OK);
    let data = body
        .strip_prefix("event: run\ndata: ")
        .and_then(|rest| rest.strip_suffix("\n\n"))
        .unwrap_or_else(|| panic!("one final run event: {body:?}"));
    let info: RunInfo = serde_json::from_str(data).unwrap();
    assert_eq!(info.status, RunStatus::Failed);
    assert_eq!(
        info.error.map(|e| e.code).as_deref(),
        Some("proxy_not_running")
    );

    let (status, body) = call(&app, Method::GET, &run_path("r-1"), None).await;
    assert_eq!(status, StatusCode::OK);
    let read: RunInfo = serde_json::from_str(&body).unwrap();
    assert_eq!(read.status, RunStatus::Failed);
}

#[tokio::test]
async fn the_list_is_newest_first_and_cancel_answers_with_the_run() {
    let (_, app) = test_state_and_app(CorsConfig::AllowAll).await;
    for id in ["older", "newer"] {
        call(&app, Method::PUT, &run_path(id), Some(chat())).await;
    }

    let (status, body) = call(&app, Method::GET, RUNS_PATH, None).await;
    assert_eq!(status, StatusCode::OK);
    let list: RunList = serde_json::from_str(&body).unwrap();
    let ids: Vec<&str> = list.runs.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["newer", "older"]);

    let (status, body) = call(&app, Method::POST, &run_cancel_path("older"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let info: RunInfo = serde_json::from_str(&body).unwrap();
    assert_eq!(info.id, "older");
    assert!(info.status.is_terminal());
}

/// A wrap-up answers with the run as it stands, as cancel does, and ends
/// nothing: a run still going goes on after it and completes.
#[tokio::test]
async fn a_wrap_up_answers_with_the_run_and_the_run_goes_on_to_complete() {
    let (state, app) = test_state_and_app(CorsConfig::AllowAll).await;
    let spec = RunSpec {
        kind: RunKind::Agent,
        model: Some("qwen".to_owned()),
        conversation_id: None,
        can_wrap_up: false,
    };
    let Ok(Reservation::New(reserved)) = state.runs.reserve(RunScope::Local, "going", spec) else {
        panic!("a new run");
    };
    let (go_on, told) = tokio::sync::oneshot::channel::<()>();
    let work = |log: RunLog| -> RunWork {
        Box::pin(async move {
            log.started();
            told.await.ok();
            log.append(r#"{"type":"text_delta","content":"after"}"#.to_owned())
                .ok();
            Ok(())
        })
    };
    reserved.start(work, Box::new(|_, _| Box::pin(async { Ok(()) })));
    while state.runs.get(&RunScope::Local, "going").unwrap().status != RunStatus::InProgress {
        tokio::task::yield_now().await;
    }

    let (status, body) = call(&app, Method::POST, &run_wrap_up_path("going"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let info: RunInfo = serde_json::from_str(&body).unwrap();
    assert_eq!(info.id, "going");
    assert_eq!(info.status, RunStatus::InProgress);

    go_on.send(()).ok();
    let (_, events) = call(&app, Method::GET, &run_events_path("going", 0), None).await;
    let end = events
        .rsplit_once("event: run\ndata: ")
        .and_then(|(_, rest)| rest.strip_suffix("\n\n"))
        .unwrap_or_else(|| panic!("a final run event: {events:?}"));
    let ended: RunInfo = serde_json::from_str(end).unwrap();
    assert_eq!(ended.status, RunStatus::Completed, "nothing ended it");
    assert!(events.contains("after"), "it went on: {events:?}");
}

#[tokio::test]
async fn refusals_use_the_daemons_error_body_with_the_runs_code() {
    let (state, app) = test_state_and_app(CorsConfig::AllowAll).await;
    state
        .runs
        .create(RunScope::Device("phone".into()), "phones", chat())
        .unwrap();

    let cases = [
        (
            Method::PUT,
            run_path("not.an.id"),
            Some(chat()),
            400,
            "invalid_request",
        ),
        (
            Method::PUT,
            run_path("r-2"),
            Some(json!([1, 2])),
            400,
            "invalid_request",
        ),
        (Method::GET, run_path("nobody"), None, 404, "not_found"),
        (
            Method::POST,
            run_cancel_path("nobody"),
            None,
            404,
            "not_found",
        ),
        (
            Method::POST,
            run_wrap_up_path("nobody"),
            None,
            404,
            "not_found",
        ),
        (
            Method::GET,
            run_events_path("nobody", 0),
            None,
            404,
            "not_found",
        ),
        (
            Method::GET,
            run_events_path("phones", 0),
            None,
            403,
            "not_yours",
        ),
        (
            Method::PUT,
            run_path("phones"),
            Some(chat()),
            409,
            "conflict",
        ),
    ];
    for (method, uri, body, status, code) in cases {
        let (got, text) = call(&app, method.clone(), &uri, body).await;
        assert_eq!(got.as_u16(), status, "{method} {uri}: {text}");
        let error: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(error["type"], json!(code), "{method} {uri}: {text}");
        assert_eq!(error["status"], json!(status));
        assert!(error["error"].is_string());
    }
}

/// A run's body carries its images inline, so the door reads one as long
/// as the proxy's own run door does, and refuses a longer one with the
/// proxy's code.
#[tokio::test]
async fn a_put_reads_a_body_long_enough_for_images() {
    let (_, app) = test_state_and_app(CorsConfig::AllowAll).await;
    let chat_of = |megabytes: usize| {
        let url = format!("data:image/png;base64,{}", "A".repeat(megabytes << 20));
        json!({
            "model": "qwen",
            "messages": [{ "role": "user", "content": [
                { "type": "text", "text": "what is this?" },
                { "type": "image_url", "image_url": { "url": url } },
            ]}],
        })
    };

    let (status, text) = call(&app, Method::PUT, &run_path("r-big"), Some(chat_of(22))).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        &text[..text.len().min(300)]
    );

    assert_eq!(MAX_BODY_BYTES, 32 << 20);
    let (status, text) = call(&app, Method::PUT, &run_path("r-over"), Some(chat_of(33))).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{text}");
    let error: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(error["type"], json!("request_too_large"), "{text}");
    assert_eq!(
        error["error"],
        json!("The request body is over the 32 MiB limit.")
    );
    let (status, _) = call(&app, Method::GET, &run_path("r-over"), None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a refused body started a run"
    );
}

#[tokio::test]
async fn this_machine_sees_and_cancels_a_devices_run() {
    let (state, app) = test_state_and_app(CorsConfig::AllowAll).await;
    state
        .runs
        .create(RunScope::Device("phone".into()), "phones", chat())
        .unwrap();

    let (status, body) = call(&app, Method::GET, RUNS_PATH, None).await;
    assert_eq!(status, StatusCode::OK);
    let list: RunList = serde_json::from_str(&body).unwrap();
    assert_eq!(list.runs[0].device.as_deref(), Some("phone"));
    let (status, _) = call(&app, Method::POST, &run_cancel_path("phones"), None).await;
    assert_eq!(status, StatusCode::OK);
}

/// An error's message can quote a device's reply, so this machine's routes
/// answer a device's failed run with its code and fixed text.
#[tokio::test]
async fn a_devices_error_text_stays_with_the_device() {
    let (state, app) = test_state_and_app(CorsConfig::AllowAll).await;
    let phone = RunScope::Device("phone".into());
    state.runs.create(phone.clone(), "phones", chat()).unwrap();
    let own = loop {
        let info = state.runs.get(&phone, "phones").unwrap();
        if info.status.is_terminal() {
            break info;
        }
        tokio::task::yield_now().await;
    };
    let real = own.error.expect("it failed").message;
    assert!(real.contains("proxy is not running"), "{real}");

    let (_, one) = call(&app, Method::GET, &run_path("phones"), None).await;
    let (_, all) = call(&app, Method::GET, RUNS_PATH, None).await;
    let (_, cancelled) = call(&app, Method::POST, &run_cancel_path("phones"), None).await;
    for body in [one, all, cancelled] {
        assert!(
            body.contains("proxy_not_running"),
            "the code is kept: {body}"
        );
        assert!(
            !body.contains(&real),
            "the device's text reached this machine: {body}"
        );
    }
}

/// The service graph hands the daemon's registry to its proxy, so the door a
/// paired device reaches serves these same runs.
#[tokio::test]
async fn the_proxy_is_handed_the_daemons_runs() {
    let (state, _) = test_state_and_app(CorsConfig::AllowAll).await;
    let phone = RunScope::Device("phone".into());
    state.runs.create(phone.clone(), "phones", chat()).unwrap();

    let bound = state.proxy.runs().expect("the graph binds the runs");
    assert_eq!(bound.list(&phone).runs[0].id, "phones");
}
