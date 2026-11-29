//! A run's event stream as the CLI reads it.

use std::ops::ControlFlow;

use futures_util::stream;
use gglib_core::domain::runs::{RunInfo, RunKind, RunStatus};
use gglib_core::sse::DataFrames;

use super::{RunItem, drain_items, read_events};

fn ended() -> RunInfo {
    RunInfo {
        id: "r1".into(),
        kind: RunKind::Chat,
        status: RunStatus::Completed,
        model: None,
        device: None,
        created_at_ms: 1,
        finished_at_ms: Some(2),
        conversation_id: None,
        last_seq: 2,
        error: None,
        frames: gglib_core::domain::runs::RunFrames::Openai,
        can_wrap_up: false,
    }
}

fn wire() -> String {
    format!(
        ": keep-alive\n\nid: 1\ndata: {{\"a\":1}}\n\nid: 2\ndata: caf\u{e9}\n\nevent: run\ndata: {}\n\n",
        serde_json::to_string(&ended()).unwrap()
    )
}

#[test]
fn frames_carry_their_number_and_the_run_event_its_final_state() {
    let mut frames = DataFrames::unbounded();
    let items = drain_items(&mut frames, wire().as_bytes()).unwrap();
    assert_eq!(
        items,
        [
            RunItem::Frame {
                seq: 1,
                data: "{\"a\":1}".into()
            },
            RunItem::Frame {
                seq: 2,
                data: "caf\u{e9}".into()
            },
            RunItem::End(ended()),
        ]
    );
}

/// Split one byte at a time, so the `é` arrives in two halves.
#[tokio::test]
async fn a_stream_in_pieces_reads_whole_and_returns_the_end() {
    let bytes = wire().into_bytes();
    let chunks: Vec<Result<Vec<u8>, std::io::Error>> = bytes.iter().map(|b| Ok(vec![*b])).collect();
    let mut seen = Vec::new();

    let end = read_events(stream::iter(chunks), |item| {
        seen.push(format!("{item:?}"));
        ControlFlow::Continue(())
    })
    .await
    .unwrap();

    assert_eq!(end, Some(ended()));
    assert_eq!(seen.len(), 3);
    assert!(seen[1].contains("caf\u{e9}"), "{seen:?}");
}

#[tokio::test]
async fn a_break_stops_reading_with_no_end() {
    let chunks = vec![Ok::<_, std::io::Error>(wire().into_bytes())];
    let mut frames = 0;

    let end = read_events(stream::iter(chunks), |_| {
        frames += 1;
        ControlFlow::Break(())
    })
    .await
    .unwrap();

    assert_eq!((end, frames), (None, 1));
}

#[test]
fn an_event_with_data_and_no_number_is_refused() {
    let mut frames = DataFrames::unbounded();
    let error = drain_items(&mut frames, b"id: one\ndata: {}\n\n").unwrap_err();
    assert_eq!(error.to_string(), "an event without its number");

    let error = drain_items(&mut frames, b"data: {}\n\n").unwrap_err();
    assert_eq!(error.to_string(), "an event without its number");
}

/// A drawing run's stream, as `contracts/runs/preview_stream.txt` pins it:
/// a tool's preview between its numbered frames carries no number, and is
/// passed over, so the frames and the run's end read as ever.
#[test]
fn a_tools_preview_between_the_frames_is_passed_over() {
    let wire = include_str!("../../../../contracts/runs/preview_stream.txt");
    let mut frames = DataFrames::unbounded();

    let items = drain_items(&mut frames, wire.as_bytes()).expect("the stream reads");

    let numbers: Vec<u32> = items
        .iter()
        .filter_map(|item| match item {
            RunItem::Frame { seq, .. } => Some(*seq),
            RunItem::End(_) => None,
        })
        .collect();
    assert_eq!(numbers, [1, 2]);
    assert!(matches!(items.last(), Some(RunItem::End(info)) if info.id == "r1"));
    let shown = format!("{items:?}");
    assert!(!shown.contains("iVBORw0KGgo"), "{shown}");
}

/// An agent run's stream while the model thinks, as
/// `contracts/runs/thinking_stream.txt` pins it: the thinking line between
/// the numbered frames carries no number and is passed over, so the frames
/// and the run's end read as ever and the line is not shown.
#[test]
fn a_thinking_line_between_the_frames_is_passed_over() {
    let wire = include_str!("../../../../contracts/runs/thinking_stream.txt");
    let mut frames = DataFrames::unbounded();

    let items = drain_items(&mut frames, wire.as_bytes()).expect("the stream reads");

    let numbers: Vec<u32> = items
        .iter()
        .filter_map(|item| match item {
            RunItem::Frame { seq, .. } => Some(*seq),
            RunItem::End(_) => None,
        })
        .collect();
    assert_eq!(numbers, [1, 2, 3]);
    assert!(matches!(items.last(), Some(RunItem::End(info)) if info.last_seq == 3));
    let shown = format!("{items:?}");
    assert!(!shown.contains("\\\"line\\\""), "{shown}");
}

/// A named event this reader has never heard of is passed over too, so a
/// newer daemon's side event never fails the read.
#[test]
fn an_event_of_a_name_it_does_not_know_is_passed_over() {
    let mut frames = DataFrames::unbounded();
    let items = drain_items(
        &mut frames,
        b"id: 1\ndata: {}\n\nevent: later\ndata: {\"x\":1}\n\nid: 2\ndata: {}\n\n",
    )
    .unwrap();
    assert_eq!(
        items,
        [
            RunItem::Frame {
                seq: 1,
                data: "{}".into()
            },
            RunItem::Frame {
                seq: 2,
                data: "{}".into()
            },
        ]
    );
}

/// A run whose thinking a person wrapped up, as
/// `contracts/runs/thinking_wrapped_up.txt` pins it: the mark is a numbered
/// frame like any other, read back as the agent event it was logged from.
#[test]
fn a_wrapped_up_runs_mark_is_a_numbered_frame_read_as_its_event() {
    let wire = include_str!("../../../../contracts/runs/thinking_wrapped_up.txt");
    let mut frames = DataFrames::unbounded();

    let items = drain_items(&mut frames, wire.as_bytes()).expect("the stream reads");

    let logged: Vec<(u32, &str)> = items
        .iter()
        .filter_map(|item| match item {
            RunItem::Frame { seq, data } => Some((*seq, data.as_str())),
            RunItem::End(_) => None,
        })
        .collect();
    assert_eq!(
        logged.iter().map(|(seq, _)| *seq).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
    let mark: gglib_core::domain::agent::AgentEvent = serde_json::from_str(logged[2].1).unwrap();
    assert!(matches!(
        mark,
        gglib_core::domain::agent::AgentEvent::ThinkingWrappedUp
    ));
    assert!(matches!(items.last(), Some(RunItem::End(info)) if info.last_seq == 4));
}

/// The same mark among a plain chat run's chunks
/// (`contracts/runs/thinking_wrapped_up_chat.txt`): numbered, and read
/// without failing the stream.
#[test]
fn a_plain_chat_runs_mark_reads_among_its_chunks() {
    let wire = include_str!("../../../../contracts/runs/thinking_wrapped_up_chat.txt");
    let mut frames = DataFrames::unbounded();

    let items = drain_items(&mut frames, wire.as_bytes()).expect("the stream reads");

    let marked = items.iter().any(|item| {
        matches!(item, RunItem::Frame { seq: 3, data } if data == r#"{"type":"thinking_wrapped_up"}"#)
    });
    assert!(marked, "{items:?}");
    assert!(matches!(items.last(), Some(RunItem::End(info)) if info.last_seq == 4));
}
