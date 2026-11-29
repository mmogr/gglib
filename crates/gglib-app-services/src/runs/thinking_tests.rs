//! A run's thinking line: beside the log, never in it; sent only to a reader
//! that has caught up; the current one once to a reader that joins; gone in
//! the step that logs the frame ending its stretch, and when the run ends;
//! and each stretch starting fresh.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use gglib_core::domain::runs::{RunKind, RunStatus};
use gglib_core::ports::{RunEvent, RunEvents, RunScope, RunsPort, thinking_data};

use super::cell::{RunCell, RunSpec, Step};
use super::test_executor::{Cmd, body, next, registry, until};

const LOCAL: RunScope = RunScope::Local;

const FIRST: &str = "Let me read the failing test first.";
const SECOND: &str = "The cache key ignores the quantity.";

fn logged(seq: u32, data: &str) -> RunEvent {
    RunEvent::Frame {
        seq,
        data: data.into(),
    }
}

fn line(text: &str) -> RunEvent {
    RunEvent::Thinking {
        data: thinking_data(text).into(),
    }
}

/// Nothing more arrives: with the clock paused, a second's timeout fires as
/// soon as every task is idle.
async fn nothing_more(events: &mut RunEvents) {
    let got = tokio::time::timeout(Duration::from_secs(1), events.next()).await;
    assert!(got.is_err(), "expected nothing, got {got:?}");
}

/// Whether a reader that has read `cursor` frames would be handed a line.
fn waits_with_line_at(cell: &RunCell, cursor: usize) -> bool {
    matches!(
        cell.step(cursor),
        Step::Wait {
            thinking: Some(_),
            ..
        }
    )
}

#[test]
fn the_data_is_the_line_under_its_one_key() {
    assert_eq!(
        thinking_data("Let me look at `rules.py`."),
        r#"{"line":"Let me look at `rules.py`."}"#
    );
}

#[tokio::test(start_paused = true)]
async fn a_live_reader_gets_the_line_after_the_frame_that_carried_it() {
    let (runs, executor, _) = registry();
    let script = executor.script("r1");
    runs.create(LOCAL, "r1", body("m")).unwrap();
    let mut events = runs.events(&LOCAL, "r1", 0).unwrap();

    script.send(Cmd::Frame("reasoning".into())).unwrap();
    script
        .send(Cmd::Reasoning("Let me read the failing"))
        .unwrap();
    assert_eq!(next(&mut events).await, Some(logged(1, "reasoning")));
    nothing_more(&mut events).await;

    script.send(Cmd::Frame("reasoning".into())).unwrap();
    script.send(Cmd::Reasoning(" test first.\n")).unwrap();
    assert_eq!(next(&mut events).await, Some(logged(2, "reasoning")));
    assert_eq!(next(&mut events).await, Some(line(FIRST)));
    nothing_more(&mut events).await;
}

#[tokio::test(start_paused = true)]
async fn a_reader_that_joins_while_the_model_thinks_gets_the_current_line_once() {
    let (runs, executor, _) = registry();
    let script = executor.script("r1");
    runs.create(LOCAL, "r1", body("m")).unwrap();
    script.send(Cmd::Frame("reasoning".into())).unwrap();
    script
        .send(Cmd::Reasoning("Let me read the failing test first.\n"))
        .unwrap();
    let cell = Arc::clone(&runs.lock().runs["r1"]);
    until(|| waits_with_line_at(&cell, 1)).await;

    let mut from_start = runs.events(&LOCAL, "r1", 0).unwrap();
    let mut caught_up = runs.events(&LOCAL, "r1", 1).unwrap();

    assert_eq!(next(&mut from_start).await, Some(logged(1, "reasoning")));
    assert_eq!(next(&mut from_start).await, Some(line(FIRST)));
    nothing_more(&mut from_start).await;
    assert_eq!(next(&mut caught_up).await, Some(line(FIRST)));
    nothing_more(&mut caught_up).await;
}

#[tokio::test(start_paused = true)]
async fn a_line_changes_neither_the_logs_bytes_nor_its_last_seq() {
    let (runs, executor, _) = registry();
    let script = executor.script("r1");
    runs.create(LOCAL, "r1", body("m")).unwrap();
    script.send(Cmd::Frame("reasoning".into())).unwrap();
    until(|| runs.get(&LOCAL, "r1").unwrap().last_seq == 1).await;
    let cell = Arc::clone(&runs.lock().runs["r1"]);
    let (bytes, frames) = (cell.bytes(), cell.frames());

    script
        .send(Cmd::Reasoning("Let me read the failing test first.\n"))
        .unwrap();
    let mut events = runs.events(&LOCAL, "r1", 1).unwrap();
    assert_eq!(next(&mut events).await, Some(line(FIRST)));

    assert_eq!(cell.bytes(), bytes);
    assert_eq!(cell.frames(), frames);
    assert_eq!(runs.get(&LOCAL, "r1").unwrap().last_seq, 1);
}

/// The frame that starts answer text forgets the line in the step that logs
/// it: a reader that read that frame, live or joining, gets no line after.
#[tokio::test(start_paused = true)]
async fn no_line_goes_out_after_the_frame_that_ends_its_stretch() {
    let (runs, executor, _) = registry();
    let script = executor.script("r1");
    runs.create(LOCAL, "r1", body("m")).unwrap();
    let mut live = runs.events(&LOCAL, "r1", 0).unwrap();
    script.send(Cmd::Frame("reasoning".into())).unwrap();
    script
        .send(Cmd::Reasoning("Let me read the failing test first.\n"))
        .unwrap();
    assert_eq!(next(&mut live).await, Some(logged(1, "reasoning")));
    assert_eq!(next(&mut live).await, Some(line(FIRST)));

    script.send(Cmd::EndsThinking("answer".into())).unwrap();

    assert_eq!(next(&mut live).await, Some(logged(2, "answer")));
    nothing_more(&mut live).await;
    let mut joining = runs.events(&LOCAL, "r1", 2).unwrap();
    nothing_more(&mut joining).await;
}

#[test]
fn the_ending_frame_and_the_lines_end_are_one_step() {
    let cell = cell(false);
    cell.thinking(thinking_data(FIRST));
    assert!(waits_with_line_at(&cell, 0));

    cell.append_ending_thinking("answer".to_owned()).unwrap();

    assert!(matches!(cell.step(0), Step::Frames(_)));
    assert!(!waits_with_line_at(&cell, 1));
    assert_eq!(cell.frames().len(), 1);
}

/// A plain frame and a tool's completion leave the line where it is.
#[test]
fn another_frame_leaves_the_line() {
    let cell = cell(false);
    cell.thinking(thinking_data(FIRST));
    cell.append("reasoning".to_owned()).unwrap();
    cell.append_completing("done".to_owned(), "c1").unwrap();
    assert!(waits_with_line_at(&cell, 2));
}

/// A run that has ended but whose end is still being handled shows readers
/// a wait with no line, and a late one is refused.
#[test]
fn the_end_forgets_the_line_and_refuses_a_new_one() {
    let cell = cell(true);
    cell.thinking(thinking_data(FIRST));

    assert!(cell.finish(RunStatus::Completed, None));

    assert!(!waits_with_line_at(&cell, 0));
    cell.thinking(thinking_data(SECOND));
    assert!(!waits_with_line_at(&cell, 0));
}

/// A second stretch's first line goes out at once, though the first
/// stretch's line went out in the same instant, and a paragraph the first
/// stretch left open gives the second nothing.
#[tokio::test(start_paused = true)]
async fn each_stretch_of_thinking_starts_fresh() {
    let (runs, executor, _) = registry();
    let script = executor.script("r1");
    runs.create(LOCAL, "r1", body("m")).unwrap();
    let mut live = runs.events(&LOCAL, "r1", 0).unwrap();
    script.send(Cmd::Frame("reasoning".into())).unwrap();
    script
        .send(Cmd::Reasoning("Let me read the failing test first.\n\nSo"))
        .unwrap();
    assert_eq!(next(&mut live).await, Some(logged(1, "reasoning")));
    assert_eq!(next(&mut live).await, Some(line(FIRST)));

    script.send(Cmd::EndsThinking("tool call".into())).unwrap();
    script.send(Cmd::Frame("reasoning".into())).unwrap();
    script
        .send(Cmd::Reasoning(" The cache key ignores the quantity.\n"))
        .unwrap();

    assert_eq!(next(&mut live).await, Some(logged(2, "tool call")));
    assert_eq!(next(&mut live).await, Some(logged(3, "reasoning")));
    assert_eq!(next(&mut live).await, Some(line(SECOND)));
}

/// Within a stretch a line is held four seconds after the last, and goes
/// out with the first piece after that.
#[tokio::test(start_paused = true)]
async fn a_second_line_within_four_seconds_waits_for_the_next_piece() {
    let (runs, executor, _) = registry();
    let script = executor.script("r1");
    runs.create(LOCAL, "r1", body("m")).unwrap();
    let mut live = runs.events(&LOCAL, "r1", 0).unwrap();
    script.send(Cmd::Frame("reasoning".into())).unwrap();
    script
        .send(Cmd::Reasoning(
            "Let me read the failing test first.\n\nThe cache key ignores the quantity.\n",
        ))
        .unwrap();
    assert_eq!(next(&mut live).await, Some(logged(1, "reasoning")));
    assert_eq!(next(&mut live).await, Some(line(SECOND)));

    script.send(Cmd::Frame("reasoning".into())).unwrap();
    script
        .send(Cmd::Reasoning("\nSo the fix is in one place.\n"))
        .unwrap();
    assert_eq!(next(&mut live).await, Some(logged(2, "reasoning")));
    nothing_more(&mut live).await;

    tokio::time::advance(Duration::from_secs(4)).await;
    script.send(Cmd::Reasoning(" More.")).unwrap();
    assert_eq!(
        next(&mut live).await,
        Some(line("So the fix is in one place."))
    );
}

fn cell(awaits_end: bool) -> RunCell {
    let spec = RunSpec {
        kind: RunKind::Agent,
        model: None,
        conversation_id: None,
        can_wrap_up: false,
    };
    RunCell::new("r1", LOCAL, 0, spec, awaits_end, Arc::new(|| 1_000))
}
