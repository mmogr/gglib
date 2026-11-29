//! A person asks a run to wrap up its thinking: a press is asked of the
//! run's work only while a stretch of thinking is live, once per stretch
//! unless one was not taken, naming the newest completion id; it is asked
//! as cancel is, by whoever may cancel; and it is never cancel.

use std::sync::Arc;
use std::time::Duration;

use gglib_core::domain::runs::{RunKind, RunStatus};
use gglib_core::ports::{RunScope, RunsError, RunsPort};

use super::cell::{Asked, RunCell, RunSpec};
use super::local::Reservation;
use super::registry::RunRegistry;
use super::test_executor::{Cmd, body, registry};

const LOCAL: RunScope = RunScope::Local;

fn device(name: &str) -> RunScope {
    RunScope::Device(name.to_owned())
}

fn cell(runs: &RunRegistry, id: &str) -> Arc<RunCell> {
    Arc::clone(runs.lock().runs.get(id).expect("the run"))
}

/// The press the run's work is woken to send, if one is asked for within a
/// moment.
async fn asked(cell: &RunCell) -> Option<Asked> {
    tokio::time::timeout(Duration::from_millis(100), cell.asked())
        .await
        .ok()
}

/// Let the scripted executor take every command sent so far.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(30)).await;
}

/// A run thinking under `id`: started, its completion id kept, a piece of
/// thinking logged.
async fn thinking(id: &'static str) -> (RunRegistry, tokio::sync::mpsc::UnboundedSender<Cmd>) {
    let (runs, executor, _) = registry();
    let script = executor.script("r1");
    runs.create(LOCAL, "r1", body("m")).unwrap();
    script.send(Cmd::Start).unwrap();
    script.send(Cmd::Completion(id)).unwrap();
    script.send(Cmd::Frame("{\"thinking\":1}".into())).unwrap();
    script.send(Cmd::Reasoning("Let me think.")).unwrap();
    settle().await;
    (runs, script)
}

#[tokio::test]
async fn nothing_is_asked_before_any_thinking_has_arrived() {
    let (runs, executor, _) = registry();
    let script = executor.script("r1");
    runs.create(LOCAL, "r1", body("m")).unwrap();
    let queued = runs.wrap_up(&LOCAL, "r1").unwrap();
    assert_eq!(queued.status, RunStatus::Queued);
    script.send(Cmd::Start).unwrap();
    script.send(Cmd::Completion("chatcmpl-1")).unwrap();
    script.send(Cmd::Frame("{\"progress\":1}".into())).unwrap();
    settle().await;

    let info = runs.wrap_up(&LOCAL, "r1").unwrap();

    assert_eq!(info.status, RunStatus::InProgress);
    assert!(asked(&cell(&runs, "r1")).await.is_none());
}

#[tokio::test]
async fn a_press_is_asked_while_thinking_and_names_the_newest_completion_id() {
    let (runs, script) = thinking("chatcmpl-minted").await;
    script.send(Cmd::Completion("chatcmpl-llama")).unwrap();
    settle().await;

    let info = runs.wrap_up(&LOCAL, "r1").unwrap();

    assert_eq!(info.status, RunStatus::InProgress);
    let press = asked(&cell(&runs, "r1"))
        .await
        .expect("a press is asked for");
    assert_eq!(&*press.reply, "chatcmpl-llama");
}

#[tokio::test]
async fn a_second_ask_in_a_stretch_whose_press_was_taken_or_is_under_way_asks_nothing() {
    let (runs, _script) = thinking("chatcmpl-1").await;
    let cell = cell(&runs, "r1");
    runs.wrap_up(&LOCAL, "r1").unwrap();
    runs.wrap_up(&LOCAL, "r1").unwrap();
    let press = asked(&cell).await.expect("one press");
    runs.wrap_up(&LOCAL, "r1").unwrap();
    assert!(asked(&cell).await.is_none(), "one is under way");

    cell.pressed(press.stretch, true);
    runs.wrap_up(&LOCAL, "r1").unwrap();

    assert!(asked(&cell).await.is_none(), "the stretch is pressed");
}

#[tokio::test]
async fn after_a_press_that_was_not_taken_another_may_be_asked() {
    let (runs, _script) = thinking("chatcmpl-1").await;
    let cell = cell(&runs, "r1");
    runs.wrap_up(&LOCAL, "r1").unwrap();
    let press = asked(&cell).await.expect("one press");

    cell.pressed(press.stretch, false);
    runs.wrap_up(&LOCAL, "r1").unwrap();

    assert!(asked(&cell).await.is_some());
}

#[tokio::test]
async fn once_the_answer_starts_nothing_is_asked_and_thinking_again_opens_a_new_stretch() {
    let (runs, script) = thinking("chatcmpl-1").await;
    let cell = cell(&runs, "r1");
    runs.wrap_up(&LOCAL, "r1").unwrap();
    let first = asked(&cell).await.expect("one press");
    cell.pressed(first.stretch, true);
    script
        .send(Cmd::EndsThinking("{\"text\":1}".into()))
        .unwrap();
    settle().await;
    runs.wrap_up(&LOCAL, "r1").unwrap();
    assert!(asked(&cell).await.is_none(), "the answer is being written");

    script.send(Cmd::Completion("chatcmpl-2")).unwrap();
    script.send(Cmd::Reasoning("Again.")).unwrap();
    settle().await;
    runs.wrap_up(&LOCAL, "r1").unwrap();

    let second = asked(&cell).await.expect("a new stretch is pressed anew");
    assert_eq!(&*second.reply, "chatcmpl-2");
    assert_ne!(first.stretch, second.stretch);
}

#[tokio::test]
async fn wrap_up_is_not_cancel_and_an_ended_run_is_answered_as_it_is() {
    let (runs, script) = thinking("chatcmpl-1").await;
    let cell = cell(&runs, "r1");
    runs.wrap_up(&LOCAL, "r1").unwrap();
    assert!(!cell.cancel.is_cancelled());
    assert_eq!(
        runs.get(&LOCAL, "r1").unwrap().status,
        RunStatus::InProgress
    );
    let _ = asked(&cell).await;

    script.send(Cmd::Finish(Ok(()))).unwrap();
    settle().await;
    let ended = runs.wrap_up(&LOCAL, "r1").unwrap();

    assert_eq!(ended.status, RunStatus::Completed);
    assert!(asked(&cell).await.is_none());
    assert!(!cell.cancel.is_cancelled());
}

#[tokio::test]
async fn who_may_wrap_up_a_run_is_who_may_cancel_it() {
    let (runs, _, _) = registry();
    runs.create(device("phone"), "p1", body("m")).unwrap();
    assert_eq!(
        runs.wrap_up(&device("tablet"), "p1").unwrap_err(),
        RunsError::NotFound
    );
    assert_eq!(
        runs.cancel(&device("tablet"), "p1").unwrap_err(),
        RunsError::NotFound
    );
    assert!(runs.wrap_up(&LOCAL, "p1").is_ok());
    assert!(runs.wrap_up(&device("phone"), "p1").is_ok());
    assert_eq!(
        runs.wrap_up(&LOCAL, "nobody").unwrap_err(),
        RunsError::NotFound
    );

    // A run on a hub chat is the chat's: every device may ask, as it may
    // cancel.
    let spec = RunSpec {
        kind: RunKind::Agent,
        model: Some("m".to_owned()),
        conversation_id: Some(4),
        can_wrap_up: false,
    };
    let Reservation::New(_held) = runs.reserve(device("phone"), "h1", spec).unwrap() else {
        panic!("a new run");
    };
    assert!(runs.wrap_up(&device("tablet"), "h1").is_ok());
    assert!(runs.wrap_up(&LOCAL, "h1").is_ok());
}

/// A chat run through this machine's endpoint can be wrapped up, and says so
/// from the start; a run that cannot be is asked nothing, thinking or not.
#[tokio::test]
async fn a_run_that_cannot_be_wrapped_up_is_asked_nothing() {
    let (runs, executor, _) = registry();
    let script = executor.script("h1");
    let chat = runs.create(LOCAL, "c1", body("m")).unwrap();
    assert!(chat.info.can_wrap_up);

    let spec = RunSpec {
        kind: RunKind::Agent,
        model: Some("m".to_owned()),
        conversation_id: None,
        can_wrap_up: false,
    };
    let Reservation::New(reserved) = runs.reserve(LOCAL, "h1", spec).unwrap() else {
        panic!("a new run");
    };
    assert!(!reserved.info().can_wrap_up);
    let work = |log: super::RunLog| -> super::RunWork {
        Box::pin(async move {
            log.started();
            log.completion("chatcmpl-1");
            log.reasoning("Let me think.");
            std::future::pending().await
        })
    };
    reserved.start(work, Box::new(|_, _| Box::pin(async { Ok(()) })));
    drop(script);
    settle().await;

    let info = runs.wrap_up(&LOCAL, "h1").unwrap();

    assert!(!info.can_wrap_up);
    assert!(asked(&cell(&runs, "h1")).await.is_none());
}
