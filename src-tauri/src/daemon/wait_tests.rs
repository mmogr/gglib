//! The wait for a daemon this app started: one that stops as it starts
//! fails it at once, in the daemon's words; one that answers is waited for,
//! and so is the daemon whose lock stopped it.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gglib_core::utils::process::cmd;

use super::launch::{Starting, spawn_logging};
use super::{LAUNCH_WAIT, Probe, wait_for};

/// A stand-in daemon in `dir` that follows `instructions`, started as the
/// app starts one, writing to `dir/daemon.log`, which already holds an
/// earlier start's words.
fn started(dir: &Path, instructions: &str) -> (Starting, PathBuf) {
    let program = gglib_test_proc::install(dir, "gglib", instructions);
    let log = dir.join("daemon.log");
    std::fs::write(&log, "an earlier start's words\n").unwrap();
    let spawned = spawn_logging(cmd(program), log.clone()).expect("the stand-in starts");
    (Starting::External(spawned), log)
}

/// A probe that never finds the daemon.
async fn nothing_answers() -> Probe {
    Probe::NotRunning
}

/// No other daemon holds the lock.
fn no_other() -> bool {
    false
}

#[tokio::test]
async fn a_daemon_that_stops_as_it_starts_fails_the_wait_at_once_in_its_words() {
    let dir = tempfile::tempdir().unwrap();
    let (mut starting, _) = started(
        dir.path(),
        "eprint Error: this gglib library was made by an older gglib. Nothing has been changed.\n\
         exit 1",
    );

    let began = Instant::now();
    let failed = wait_for(nothing_answers, &mut starting, no_other, LAUNCH_WAIT)
        .await
        .expect_err("a daemon that stopped is not waited for");

    assert!(
        began.elapsed() < Duration::from_secs(5),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(
        failed,
        "the gglib daemon stopped as it started, and said: Error: this gglib library was \
         made by an older gglib. Nothing has been changed."
    );
}

#[tokio::test]
async fn a_daemon_that_stops_saying_nothing_is_said_to_have_stopped_and_its_log_named() {
    let dir = tempfile::tempdir().unwrap();
    let (mut starting, log) = started(dir.path(), "exit 3");

    let failed = wait_for(nothing_answers, &mut starting, no_other, LAUNCH_WAIT)
        .await
        .expect_err("a daemon that stopped is not waited for");

    assert!(
        failed.starts_with("the gglib daemon stopped as it started ("),
        "{failed}"
    );
    assert!(
        failed.ends_with(&format!("and wrote nothing to its log, {}", log.display())),
        "{failed}"
    );
}

/// A daemon still starting is waited for until it answers.
#[tokio::test]
async fn a_daemon_that_answers_is_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let (mut starting, _) = started(dir.path(), "sleep 2");
    let mut asked = 0;
    let answers_third = || {
        asked += 1;
        let probe = if asked < 3 {
            Probe::NotRunning
        } else {
            Probe::Running
        };
        async move { probe }
    };

    assert_eq!(
        wait_for(answers_third, &mut starting, no_other, LAUNCH_WAIT).await,
        Ok(())
    );
}

/// A daemon another gglib started first holds the lock, so the one this app
/// started stops there. The wait goes on, and finds the other when it
/// answers.
#[tokio::test]
async fn a_daemon_stopped_at_the_lock_of_another_waits_for_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let (mut starting, _) = started(
        dir.path(),
        "eprint Error: a gglib daemon is already running\nexit 1",
    );
    let began = Instant::now();
    let answers_after_a_second = || {
        let probe = if began.elapsed() < Duration::from_secs(1) {
            Probe::NotRunning
        } else {
            Probe::Running
        };
        async move { probe }
    };

    assert_eq!(
        wait_for(answers_after_a_second, &mut starting, || true, LAUNCH_WAIT).await,
        Ok(())
    );
}

/// The lock is held by a daemon that never answers, and the one this app
/// started stopped: when the budget runs out, the wait fails in the words
/// of the one that stopped.
#[tokio::test]
async fn a_daemon_that_stopped_is_named_when_the_holder_of_the_lock_never_answers() {
    let dir = tempfile::tempdir().unwrap();
    let (mut starting, _) = started(
        dir.path(),
        "eprint Error: this gglib library was made by an older gglib.\nexit 1",
    );

    let failed = wait_for(
        nothing_answers,
        &mut starting,
        || true,
        Duration::from_secs(2),
    )
    .await;

    assert_eq!(
        failed,
        Err(
            "the gglib daemon stopped as it started, and said: Error: this gglib library \
             was made by an older gglib."
                .to_owned()
        )
    );
}

#[tokio::test]
async fn a_hosted_daemon_that_fails_fails_the_wait_in_its_words() {
    let (said, error) = tokio::sync::oneshot::channel();
    said.send("this gglib library was made by an older gglib".to_owned())
        .unwrap();

    let failed = wait_for(
        nothing_answers,
        &mut Starting::Hosted(error),
        no_other,
        LAUNCH_WAIT,
    )
    .await;

    assert_eq!(
        failed,
        Err(
            "the gglib daemon stopped as it started, and said: this gglib library was made \
             by an older gglib"
                .to_owned()
        )
    );
}

/// A daemon that neither answers nor stops is given the budget, and no
/// more.
#[tokio::test]
async fn a_daemon_that_neither_answers_nor_stops_runs_out_the_budget() {
    let (_said, error) = tokio::sync::oneshot::channel::<String>();

    let failed = wait_for(
        nothing_answers,
        &mut Starting::Hosted(error),
        no_other,
        Duration::from_millis(600),
    )
    .await;

    assert_eq!(
        failed,
        Err("the gglib daemon did not come up within 0s".to_owned())
    );
}
