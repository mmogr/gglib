//! A render nobody reads any more whose job stops for its cancel, as one
//! that is drawing does at the end of its step: the turn is kept until
//! `sd-server` says the job is over, nothing is killed, and the image model
//! stays loaded for the next picture.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::super::{Host, SDXL_ID, Timeline, driver, flux_like, models, served_at};
use super::{KILLED_THEN_EMPTIED, cancels, chat, draw, granted, leave, log};
use crate::sd::server::job_api::CancelOutcome;

/// How long the scripted job takes to stop once asked: the 7 s measured for
/// a cancel sent part way through a Z-Image-Turbo step.
const STOPS_IN: Duration = Duration::from_secs(7);

/// A reader that leaves while the job draws: the cancel is answered "still
/// generating", so the render keeps its turn and its lease, and the chat
/// behind it waits, until the job is over 7 s later. Then the chat is
/// served. Nothing was killed and the image model is loaded still.
#[tokio::test(start_paused = true)]
async fn a_stopped_render_keeps_the_gpu_until_its_job_is_over() {
    let jobs = Arc::new(Timeline::new(flux_like()).stopping_in(STOPS_IN));
    let host = Host::new();
    let driver = Arc::new(driver(models(), &jobs, &host));
    let (render, _rx) = draw(&driver);
    tokio::time::sleep(Duration::from_secs(40)).await;
    let chat = chat(&host);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(!chat.is_finished(), "the chat waits behind the render");

    leave(render).await;
    tokio::time::sleep(STOPS_IN.saturating_sub(Duration::from_millis(500))).await;
    assert!(!chat.is_finished(), "the job is still drawing");
    assert_eq!(host.inflight(), Some(1), "the render keeps its lease");

    tokio::time::sleep(Duration::from_secs(1)).await;
    drop(granted(chat).await);
    assert_eq!(cancels(&jobs), 8, "asked each second until it was over");
    assert!(log(&host).is_empty(), "nothing was killed");
    assert_eq!(host.inflight(), Some(0), "loaded still, with no request");

    tokio::time::sleep(Duration::from_mins(31)).await;
    assert_eq!(cancels(&jobs), 8, "and not asked again");
    assert!(log(&host).is_empty(), "nor is anything killed later");
    assert_eq!(host.inflight(), Some(0));
}

/// The next picture after one that was stopped draws on the model that
/// stayed loaded: its slot was never emptied in between.
#[tokio::test(start_paused = true)]
async fn the_next_draw_after_a_stopped_render_finds_the_model_loaded() {
    let jobs = Arc::new(Timeline::new(flux_like()).stopping_in(STOPS_IN));
    let host = Host::new();
    let driver = Arc::new(driver(models(), &jobs, &host));
    let (render, _rx) = draw(&driver);
    tokio::time::sleep(Duration::from_secs(40)).await;
    leave(render).await;
    tokio::time::sleep(STOPS_IN + Duration::from_secs(1)).await;
    assert_eq!(host.inflight(), Some(0), "loaded, with no request");
    let loaded_since = host.queue.slot(super::SLOT).map(|r| r.resident_since);

    let (again, _rx) = draw(&driver);
    let batch = again.await.unwrap().expect("drawn");

    assert_eq!(batch.images.len(), 1);
    assert_eq!(
        host.queue.slot(super::SLOT).map(|r| r.resident_since),
        loaded_since,
        "the same load"
    );
    assert_eq!(jobs.bodies.lock().unwrap().len(), 2, "one job each");
    assert!(log(&host).is_empty(), "nothing was killed");
}

/// A draw that waited in line behind the stopped render takes its turn
/// when the job is over, on the lease it already held: it is not admitted
/// again, and its job goes to the server it was admitted to.
#[tokio::test(start_paused = true)]
async fn a_draw_waiting_behind_a_stopped_render_draws_on_its_first_admission() {
    let jobs = Arc::new(Timeline::new(flux_like()).stopping_in(STOPS_IN));
    let host = Host::new();
    let driver = Arc::new(driver(models(), &jobs, &host));
    let (first, _rx) = draw(&driver);
    tokio::time::sleep(Duration::from_secs(40)).await;
    let (second, _second_rx) = draw(&driver);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(host.inflight(), Some(2), "both hold a lease");

    leave(first).await;
    tokio::time::sleep(STOPS_IN.saturating_sub(Duration::from_millis(500))).await;
    assert_eq!(jobs.bodies.lock().unwrap().len(), 1, "the second waits");

    let batch = second.await.unwrap().expect("drawn");
    assert_eq!(batch.images.len(), 1);
    assert_eq!(host.admits.load(Ordering::SeqCst), 2, "admitted once each");
    assert_eq!(
        *jobs.sent_to.lock().unwrap(),
        [
            served_at(0, SDXL_ID).base_url,
            served_at(1, SDXL_ID).base_url
        ],
        "one job each, the second through its own first admission"
    );
    assert_eq!(host.inflight(), Some(0));
    assert!(log(&host).is_empty(), "nothing was killed");
}

/// A person's Stop of the image model while a left render waits for its
/// job to stop is not kept waiting for the bound: the render retires its
/// model at its next ask.
#[tokio::test(start_paused = true)]
async fn a_stop_of_the_model_ends_the_wait_for_the_job() {
    let jobs = Arc::new(Timeline::new(flux_like()).cancelled_with(CancelOutcome::Running));
    let host = Host::new();
    let driver = Arc::new(driver(models(), &jobs, &host));
    let (render, _rx) = draw(&driver);
    tokio::time::sleep(Duration::from_secs(40)).await;
    leave(render).await;
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(log(&host).is_empty(), "waiting for the job to stop");

    assert!(host.queue.ask_render_stop(SDXL_ID), "a render holds it");
    tokio::time::sleep(Duration::from_secs(1)).await;

    assert_eq!(log(&host), KILLED_THEN_EMPTIED);
    assert_eq!(cancels(&jobs), 5, "asked at 0, 1, 2, 3 and 4 s");
    assert!(!host.queue.ask_render_stop(SDXL_ID), "no render is left");
}
