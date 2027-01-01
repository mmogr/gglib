//! Tests for [`super`]: the log read from a database with no daemon anywhere,
//! and what the table and the empty case say.

use gglib_core::domain::defects::LoopGuardTrip;
use gglib_core::domain::loop_guard_log::LoopGuardTripEvent;
use gglib_core::ports::LoopGuardTripSink;
use gglib_db::setup::setup_test_database;
use gglib_db::{LoopGuardTripWriter, SqliteLoopGuardTripLog};

use super::*;

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn printed(days: &[LoopGuardTripDay], since_days: u32) -> String {
    let mut out = Vec::new();
    render(&mut out, days, since_days, None).unwrap();
    String::from_utf8(out).unwrap()
}

#[tokio::test]
async fn the_log_is_read_from_the_database_with_no_daemon_involved() {
    let pool = setup_test_database().await.unwrap();
    let writer = LoopGuardTripWriter::spawn(pool.clone());
    let now = now_secs();
    for _ in 0..4 {
        writer.record_scan("qwen3-coder", now);
    }
    // Ten days back: outside the seven-day window read below.
    writer.record_scan("qwen3-coder", now - 10 * 86_400);
    writer.record_trip(
        LoopGuardTripEvent::new(now, "qwen3-coder", LoopGuardTrip::Stagnation).with_repeats(6, 5),
    );
    writer.shutdown().await;

    let days = read(&SqliteLoopGuardTripLog::new(pool), 7, now)
        .await
        .unwrap();

    assert_eq!(days.len(), 1, "{days:?}");
    assert_eq!(
        (days[0].scanned, days[0].trips, days[0].stagnations),
        (4, 1, 1)
    );
    assert_eq!(
        days[0].gglib_version,
        gglib_build_info::LONG_VERSION,
        "a row names the writer's build as `gglib --version` prints it"
    );
    let text = printed(&days, 7);
    assert!(text.contains("qwen3-coder"), "{text}");
    assert!(
        text.starts_with("The loop guard's log, the last 7 day(s):\n"),
        "{text}"
    );
    let row = text.lines().nth(2).expect("the window, a header and a row");
    // The five counts end the row, whatever the model and the build before
    // them hold: a build named with its commit is two words.
    let cells: Vec<&str> = row.split_whitespace().collect();
    assert_eq!(cells[cells.len() - 5..], ["4", "1", "0", "1", "0"], "{row}");
}

#[test]
fn an_empty_window_says_so_and_names_the_window() {
    let text = printed(&[], 7);
    assert!(text.contains("the last 7 day(s)"), "{text}");
    assert!(
        printed(&[], 10_000).contains("the last 90 day(s)"),
        "a window wider than the log keeps is shown as the one it reads"
    );
}

/// A build named with its commit and a model name longer than the old fixed
/// widths keep every column under its header, beside a row an older gglib
/// wrote with its version alone.
#[test]
fn wide_values_keep_the_columns_in_line() {
    let day = |model_name: &str, gglib_version: &str| LoopGuardTripDay {
        day: "2026-11-09".to_owned(),
        model_name: model_name.to_owned(),
        gglib_version: gglib_version.to_owned(),
        scanned: 12,
        trips: 1,
        loops: 1,
        stagnations: 0,
        sessions: 1,
    };
    let text = printed(
        &[
            day(
                "Qwen3.8-27B-Uncensored-Aggressive-MTP",
                "0.44.0 (b0febaa93f43)",
            ),
            day("gemma", "0.30.1"),
        ],
        7,
    );
    let lines: Vec<&str> = text.lines().skip(1).take(3).collect();
    let version_at = lines[0].find("VERSION").unwrap();
    // SCANNED is right-aligned: its count ends where the header ends.
    let scanned_end = lines[0].find("SCANNED").unwrap() + "SCANNED".len();
    for (row, version) in lines[1..].iter().zip(["0.44.0 (b0febaa93f43)", "0.30.1"]) {
        assert_eq!(row.find(version), Some(version_at), "{text}");
        assert_eq!(row.find(" 12 ").map(|i| i + 3), Some(scanned_end), "{text}");
    }
}

/// An installed release and a build of `main` made since, on one day with one
/// model: the build is what tells the two rows apart, so a terminal of the
/// usual width keeps it and gives up a count column.
#[test]
fn two_builds_of_one_version_are_told_apart_at_eighty_columns() {
    let day = |gglib_version: &str, scanned: u64| LoopGuardTripDay {
        day: "2027-01-01".to_owned(),
        model_name: "Qwen3-4B-Instruct-2507".to_owned(),
        gglib_version: gglib_version.to_owned(),
        scanned,
        trips: 0,
        loops: 0,
        stagnations: 0,
        sessions: 0,
    };
    let (release, source) = ("0.44.0 (b0febaa93f43)", "0.44.0 (0f9e8d7c6b5a)");
    let mut out = Vec::new();
    render(&mut out, &[day(release, 4), day(source, 9)], 7, Some(80)).unwrap();
    let text = String::from_utf8(out).unwrap();

    let table: Vec<&str> = text.lines().skip(1).take(3).collect();
    assert!(table[0].contains("VERSION"), "{text}");
    assert!(
        table[0].contains("SCANNED") && table[0].contains("TRIPS"),
        "{text}"
    );
    assert!(table[1].contains(release), "{text}");
    assert!(table[2].contains(source), "{text}");
    for line in &table {
        let wide = line.chars().count();
        assert!(wide <= 80, "{wide} wide\n{text}");
    }
}
