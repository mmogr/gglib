//! A large file fetched as ranges at once, through the real
//! `download_into_place`, against the stand-in Hub and CDN (`hub_pair.rs`).
//!
//! The quiet time is real, as in `address_tests.rs`: the servers are real
//! sockets. Every value is small, so no test waits long.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gglib_core::hub_limit::{HubBucket, HubGate};
use tokio_util::sync::CancellationToken;

use super::RangePlan;
use crate::executor::NoticeCallback;
use crate::executor::feed::tests::slow_disk_for;
use crate::executor::hub_pair::{Fault, HubPair, Options, Refusal, Rule};
use crate::executor::native::tests::{Fixture, body_of, request};
use crate::executor::native::{
    NativeDownload, NativeError, build_client, download_file, download_into_place,
};
use crate::executor::progress::RawProgress;

/// Bytes in a chunk.
const CHUNK: usize = 64 * 1024;

/// The file's length: five whole chunks and a short sixth.
const LEN: usize = 5 * CHUNK + 1234;

/// The quiet time the tests run with, unless one says otherwise.
const QUIET: Duration = Duration::from_secs(1);

/// How long a download may take before it counts as hung.
const HUNG: Duration = Duration::from_secs(20);

/// Four connections, a window of four, ranges when more than a chunk is
/// left, and a slow chunk asked again only after longer than any test runs.
const fn plan() -> RangePlan {
    RangePlan {
        connections: 4,
        chunk_bytes: CHUNK as u64,
        window: 4,
        least_left: CHUNK as u64,
        head_after: Duration::from_mins(1),
    }
}

fn ranged<'a>(url: &'a str, fx: &'a Fixture, size: Option<usize>) -> NativeDownload<'a> {
    NativeDownload {
        stall_after: QUIET,
        ranges: plan(),
        ..request(url, &fx.dest, size.map(|len| len as u64), None)
    }
}

fn with_faults(faults: Vec<Rule>) -> Options {
    Options {
        faults,
        ..Options::default()
    }
}

/// Run `req` with a gate of its own, bounded by [`HUNG`].
async fn run(req: &NativeDownload<'_>) -> Result<(), NativeError> {
    tokio::time::timeout(HUNG, download_file(&build_client(), req))
        .await
        .expect("the download ends")
}

/// A sink for the row's notes, and what it has been sent.
fn noting() -> (NoticeCallback, Arc<Mutex<Vec<String>>>) {
    let notes = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&notes);
    let notice = Arc::new(move |note: &str| sink.lock().unwrap().push(note.to_owned()));
    (notice, notes)
}

/// The notes that say the download reconnects.
fn reconnects(notes: &Mutex<Vec<String>>) -> Vec<String> {
    let notes = notes.lock().unwrap();
    notes
        .iter()
        .filter(|note| note.contains("reconnecting"))
        .cloned()
        .collect()
}

/// The first byte a `Range: bytes=a-b` or `bytes=a-` asks for.
fn first_byte(range: &str) -> usize {
    let (first, _) = range
        .strip_prefix("bytes=")
        .and_then(|rest| rest.split_once('-'))
        .expect("a byte range");
    first.parse().expect("a number")
}

/// The bounded range of every chunk from byte `from` to the end.
fn chunks_from(from: usize) -> Vec<String> {
    (from..LEN)
        .step_by(CHUNK)
        .map(|first| format!("bytes={first}-{}", (first + CHUNK).min(LEN) - 1))
        .collect()
}

/// The ranges the CDN was asked for, every one bounded, sorted by their
/// first byte.
fn sorted_ranges(pair: &HubPair) -> Vec<String> {
    let mut ranges: Vec<String> = pair
        .cdn_ranges()
        .into_iter()
        .map(|range| range.expect("every request asks for a range"))
        .collect();
    ranges.sort_by_key(|range| first_byte(range));
    ranges
}

/// The file is asked for chunk by chunk, each a bounded range to the
/// CDN with no token, after one lookup; it arrives whole and checked, and
/// the bytes on disk the row is told never fall and stand only at a
/// chunk's end.
#[tokio::test]
async fn a_large_file_is_fetched_as_bounded_ranges_after_one_lookup() {
    let file = body_of(LEN);
    let pair = HubPair::start(file.clone(), Options::default()).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let seen = Arc::new(Mutex::new(Vec::<RawProgress>::new()));
    let sink = Arc::clone(&seen);
    let req = NativeDownload {
        token: Some("hf_secret"),
        progress: Some(Arc::new(move |raw| sink.lock().unwrap().push(raw))),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.resolves(), 1);
    assert_eq!(sorted_ranges(&pair), chunks_from(0));
    assert!(!pair.cdn_saw_authorization());
    let written: Vec<u64> = seen.lock().unwrap().iter().map(|raw| raw.written).collect();
    assert!(written.windows(2).all(|w| w[0] <= w[1]), "{written:?}");
    assert!(
        written
            .iter()
            .all(|&at| at % CHUNK as u64 == 0 || at == LEN as u64),
        "{written:?}"
    );
    assert_eq!(written.last(), Some(&(LEN as u64)));
}

/// A part on disk is carried on from: the first range starts at its end,
/// and the file's digest covers the bytes that were already there.
#[tokio::test]
async fn a_part_on_disk_is_carried_on_from_in_ranges() {
    let file = body_of(LEN);
    let pair = HubPair::start(file.clone(), Options::default()).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let on_disk = 100_000;
    std::fs::write(fx.part_of(&file), &file[..on_disk]).unwrap();

    run(&ranged(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect("the file arrives, its digest checked");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(sorted_ranges(&pair), chunks_from(on_disk));
}

/// While the chunk the writer waits on is held, no chunk at or beyond the
/// window past it is asked for, though the other three are in and their
/// connections free: none is asked before the held chunk's second request.
#[tokio::test]
async fn no_chunk_beyond_the_window_is_asked_while_the_head_is_held() {
    let file = body_of(LEN);
    let held = Rule::chunk(0, CHUNK, Fault::Stall { after: 1000 }).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![held])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let seen = Arc::new(Mutex::new(Vec::<RawProgress>::new()));
    let sink = Arc::clone(&seen);
    let req = NativeDownload {
        progress: Some(Arc::new(move |raw| sink.lock().unwrap().push(raw))),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req)
        .await
        .expect("the file arrives after the reconnect");

    // While the head is held, the row is told the bytes received and the
    // bytes on disk apart: the chunks behind the head are received and
    // not yet written.
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter()
            .any(|raw| raw.written == 0 && raw.received >= 3 * CHUNK as u64),
        "{seen:?}"
    );
    assert!(
        seen.iter().all(|raw| raw.written <= raw.received),
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .all(|raw| raw.written % CHUNK as u64 == 0 || raw.written == LEN as u64),
        "the bytes on disk stand at a chunk's end: {seen:?}"
    );

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    let ranges: Vec<String> = pair.cdn_ranges().into_iter().flatten().collect();
    // The head's second request: the window's requests arrive in no set
    // order, so the first to arrive need not be the head's.
    let again = ranges
        .iter()
        .enumerate()
        .filter(|(_, range)| first_byte(range) == 0)
        .nth(1)
        .expect("the head is asked again after its connection goes quiet")
        .0;
    // The next pass asks its own window at once, in no set order; a chunk
    // past it waits for the head again, so it arrives after the head's
    // second request.
    let beyond = |range: &String| first_byte(range) >= 4 * CHUNK;
    assert!(!ranges[..again].iter().any(beyond), "{ranges:?}");
    assert!(ranges[again..].iter().any(beyond), "{ranges:?}");
}

/// A window wider than the connections: while the chunk the writer waits
/// on is held, a connection that finishes its chunk starts the next, as far
/// as the window and no further. With two connections and a window of
/// four, the first four requests are for chunks 0 to 3, and none is for a
/// chunk past them before the held chunk's second request.
#[tokio::test]
async fn a_freed_connection_goes_on_to_the_windows_end_while_the_head_is_held() {
    let file = body_of(LEN);
    let held = Rule::chunk(0, CHUNK, Fault::Stall { after: 1000 }).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![held])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = NativeDownload {
        ranges: RangePlan {
            connections: 2,
            window: 4,
            ..plan()
        },
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req)
        .await
        .expect("the file arrives after the reconnect");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    let ranges: Vec<String> = pair.cdn_ranges().into_iter().flatten().collect();
    let again = ranges
        .iter()
        .enumerate()
        .filter(|(_, range)| first_byte(range) == 0)
        .nth(1)
        .expect("the head is asked again after its connection goes quiet")
        .0;
    // The first pass can ask for nothing else until the held chunk's quiet
    // time is up, so the first four requests are all its own. The second
    // pass's arrive in no set order.
    let mut first: Vec<usize> = ranges[..4].iter().map(|r| first_byte(r)).collect();
    first.sort_unstable();
    assert_eq!(first, [0, CHUNK, 2 * CHUNK, 3 * CHUNK], "{ranges:?}");
    let beyond = |range: &String| first_byte(range) >= 4 * CHUNK;
    assert!(!ranges[..again].iter().any(beyond), "{ranges:?}");
}

/// The chunk the writer waits on, slow while every other is in, is asked
/// for once more on another connection; the first to finish is kept, and
/// no reconnect is counted.
#[tokio::test]
async fn a_slow_head_is_asked_again_and_the_first_answer_kept() {
    let file = body_of(LEN);
    let slow = Rule::chunk(0, CHUNK, Fault::Delay(Duration::from_secs(3))).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![slow])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        stall_after: Duration::from_secs(5),
        ranges: RangePlan {
            head_after: Duration::from_millis(50),
            ..plan()
        },
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    let began = std::time::Instant::now();
    run(&req).await.expect("the file arrives");

    assert!(
        began.elapsed() < Duration::from_secs(2),
        "the second answer was kept"
    );
    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    let head = &chunks_from(0)[0];
    let asked = pair.cdn_ranges().into_iter().flatten();
    assert_eq!(asked.filter(|range| range == head).count(), 2);
    assert_eq!(reconnects(&notes), Vec::<String>::new());
}

/// An address that lapses while ranges are under way is looked up once
/// more, and the file arrives with no reconnect.
///
/// How many of the requests meet the lapse depends on the order they
/// reach the stand-in in, so this asserts only what holds whatever that
/// order: one lapse, one lookup more. That a lapse met by several at once
/// is looked up once is pinned in `address_tests.rs`
/// (`ranges_that_meet_a_lapse_together_look_it_up_once`).
#[tokio::test]
async fn a_lapse_under_ranges_is_looked_up_once_more() {
    let file = body_of(LEN);
    let lapse = Rule::chunk(1, CHUNK, Fault::Lapse).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![lapse])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req)
        .await
        .expect("the file arrives from the fresh address");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.resolves(), 2);
    assert_eq!(reconnects(&notes), Vec::<String>::new());
}

/// A range answered with the whole file (200): ranges are not honoured, so
/// the rest comes over one connection, from the part, with nothing written
/// from that answer and no reconnect counted.
#[tokio::test]
async fn a_range_answered_whole_falls_back_to_one_connection() {
    let file = body_of(LEN);
    let whole = Rule::chunk(2, CHUNK, Fault::IgnoreRange).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![whole])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req)
        .await
        .expect("the file arrives over one connection");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    let ranges = pair.cdn_ranges();
    let open_ended = ranges
        .iter()
        .filter(|range| range.as_deref().is_none_or(|range| range.ends_with('-')))
        .count();
    assert_eq!(open_ended, 1, "{ranges:?}");
    assert_eq!(reconnects(&notes), Vec::<String>::new());
}

/// A 429 from the CDN for a chunk asked once the front has moved is not
/// the Hub's rate limit: the gate stays open, and the download reconnects
/// and finishes.
#[tokio::test]
async fn a_429_from_the_cdn_for_a_chunk_reconnects_and_leaves_the_gate_open() {
    let file = body_of(LEN);
    // Chunk 5 is past the first window: it is asked only once a chunk is
    // on its way to disk.
    let refused = Rule::chunk(5, CHUNK, Fault::Limited { t: 300 }).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![refused])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };
    let gate = HubGate::new();

    tokio::time::timeout(HUNG, download_into_place(&build_client(), &req, &gate))
        .await
        .expect("the download is not held at the gate")
        .expect("the file arrives after a reconnect");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(
        gate.closed(HubBucket::Resolvers, tokio::time::Instant::now()),
        None
    );
    assert_eq!(pair.resolves(), 1);
    assert_eq!(
        reconnects(&notes),
        ["connection lost, reconnecting (1 of 3)…"]
    );
    let notes = notes.lock().unwrap().clone();
    assert!(notes.iter().all(|n| !n.contains("rate limit")), "{notes:?}");
}

/// A cancel part-way ends the download at once; the part holds a prefix of
/// the file, and a second call carries on from it and finishes.
#[tokio::test]
async fn a_cancel_part_way_keeps_a_prefix_that_the_next_call_carries_on() {
    let file = body_of(LEN);
    let held = Rule::chunk(3, CHUNK, Fault::Stall { after: 0 }).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![held])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let cancel = CancellationToken::new();
    let on_reading = cancel.clone();
    let req = NativeDownload {
        stall_after: Duration::from_secs(10),
        cancel: Some(cancel.clone()),
        // Cancel once the three chunks before the held one are handed over.
        progress: Some(Arc::new(move |raw: RawProgress| {
            if raw.written >= 3 * CHUNK as u64 {
                on_reading.cancel();
            }
        })),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    let began = std::time::Instant::now();
    let err = run(&req).await.expect_err("the cancel ends it");

    assert!(matches!(err, NativeError::Cancelled), "got {err:?}");
    assert!(cancel.is_cancelled());
    assert!(began.elapsed() < Duration::from_secs(5), "ended at once");
    let part = std::fs::read(fx.part_of(&file)).unwrap();
    assert_eq!(part.len(), 3 * CHUNK);
    assert_eq!(part, file[..part.len()]);

    let asked = pair.cdn_count();
    run(&ranged(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect("the second call finishes");
    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    let again: Vec<_> = pair.cdn_ranges()[asked..]
        .iter()
        .map(|range| first_byte(range.as_deref().expect("a range")))
        .collect();
    assert_eq!(again.iter().min(), Some(&(3 * CHUNK)), "{again:?}");
}

/// The lookup after a lapse finds the Hub serving other bytes than the
/// download's own SHA-256: the download is refused, nothing of the other
/// file taken and nothing spliced.
#[tokio::test]
async fn a_file_changed_by_the_lookup_after_a_lapse_is_refused_in_ranges() {
    let new: Vec<u8> = body_of(LEN + 500).into_iter().rev().collect();
    let options = Options {
        change: Some((1, new)),
        ..with_faults(vec![Rule::chunk(2, CHUNK, Fault::Lapse).first(1)])
    };
    let pair = HubPair::start(body_of(LEN), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();

    let refused = run(&ranged(&url, &fx, None).checked(pair.sha256())).await;

    assert!(
        matches!(&refused, Err(NativeError::OtherBytes { listed, .. }) if listed == pair.sha256()),
        "{refused:?}"
    );
    assert!(!fx.dest.exists(), "nothing spliced is published");
    assert_eq!(pair.resolves(), 2);
}

/// A connection that goes quiet on a chunk the writer is not yet waiting
/// on ends the pass: one reconnect is counted on the row, and the download
/// finishes.
#[tokio::test]
async fn a_quiet_range_ends_the_pass_and_counts_one_reconnect() {
    let file = body_of(LEN);
    let quiet = Rule::chunk(2, CHUNK, Fault::Stall { after: 100 }).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![quiet])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives after a reconnect");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    let said = reconnects(&notes);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].ends_with("reconnecting (1 of 3)…"), "{said:?}");
}

/// At or under the plan's least bytes left, or with one connection, the
/// file is asked for in one open-ended request, as before ranges.
#[tokio::test]
async fn little_left_or_one_connection_is_one_request() {
    let file = body_of(LEN);

    let pair = HubPair::start(file.clone(), Options::default()).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = NativeDownload {
        ranges: RangePlan::one_connection(),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };
    run(&req).await.expect("the file arrives");
    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.cdn_ranges(), [None]);

    let pair = HubPair::start(file.clone(), Options::default()).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = NativeDownload {
        ranges: RangePlan {
            least_left: LEN as u64,
            ..plan()
        },
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };
    run(&req).await.expect("the file arrives");
    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.cdn_ranges(), [None]);

    let pair = HubPair::start(file.clone(), Options::default()).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let on_disk = 100_000;
    std::fs::write(fx.part_of(&file), &file[..on_disk]).unwrap();
    let req = NativeDownload {
        ranges: RangePlan {
            least_left: (LEN - on_disk) as u64,
            ..plan()
        },
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };
    run(&req).await.expect("the file arrives");
    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.cdn_ranges(), [Some(format!("bytes={on_disk}-"))]);
}

/// A small file the Hub serves itself, with the desktop's plan: its answer
/// to the lookup is read over one connection, and `resolve/` is asked
/// once.
#[tokio::test]
async fn a_small_file_on_the_hub_is_read_from_the_lookups_own_answer() {
    let file = body_of(64);
    let options = Options {
        small_file: true,
        ..Options::default()
    };
    let pair = HubPair::start(file.clone(), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = NativeDownload {
        ranges: RangePlan::for_connections(16),
        ..ranged(&url, &fx, Some(file.len())).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!((pair.resolves(), pair.hub_count()), (1, 2));
    assert_eq!(pair.cdn_count(), 0);
}

/// A part of wrong bytes, completed by ranges, fails the check, and the
/// part is removed.
#[tokio::test]
async fn a_part_of_wrong_bytes_fails_the_check_after_the_ranges() {
    let pair = HubPair::start(body_of(LEN), Options::default()).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    std::fs::write(fx.part_of(&body_of(LEN)), vec![0xff_u8; 100_000]).unwrap();

    let err = run(&ranged(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect_err("wrong bytes are caught");

    match err {
        NativeError::ChecksumMismatch { expected, .. } => assert_eq!(expected, pair.sha256()),
        other => panic!("got {other:?}"),
    }
    assert_eq!(sorted_ranges(&pair), chunks_from(100_000));
    assert!(!fx.part_of(&body_of(LEN)).exists());
    assert!(!fx.dest.exists());
}

/// The desktop's 16 connections are 16 at once with a window of 32, 8 MiB
/// chunks, ranges past 32 MiB left, and a slow chunk asked again after
/// 2 s; the count is the one passed in and the window twice it, and one,
/// or none, is one connection.
#[test]
fn the_plans_are_the_desktops_and_one_connection() {
    let desktop = RangePlan::for_connections(16);
    assert_eq!(
        (desktop.connections, desktop.chunk_bytes, desktop.window),
        (16, 8 << 20, 32)
    );
    assert_eq!(
        (desktop.least_left, desktop.head_after),
        (32 << 20, Duration::from_secs(2))
    );
    let four = RangePlan::for_connections(4);
    assert_eq!((four.connections, four.window), (4, 8));
    assert!(RangePlan::for_connections(1).is_one_connection());
    assert!(RangePlan::for_connections(0).is_one_connection());
    assert!(!RangePlan::for_connections(2).is_one_connection());
}

/// A plan whose chunk the writer waits on is asked again after 50 ms.
fn quick_head() -> RangePlan {
    RangePlan {
        head_after: Duration::from_millis(50),
        ..plan()
    }
}

/// Download the file whose head chunk the CDN answers as `first` the first
/// time and as `second` the second, with the quiet time `quiet` and the
/// head asked again after `head_after`: the file arrives with no reconnect,
/// and the head was asked for twice.
async fn head_twins(first: Fault, second: Fault, quiet: Duration, head_after: Duration) {
    let file = body_of(LEN);
    let faults = vec![
        Rule::chunk(0, CHUNK, first).first(1),
        Rule::chunk(0, CHUNK, second).first(1),
    ];
    let pair = HubPair::start(file.clone(), with_faults(faults)).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        stall_after: quiet,
        ranges: RangePlan {
            head_after,
            ..plan()
        },
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(reconnects(&notes), Vec::<String>::new());
    let head = &chunks_from(0)[0];
    let asked = pair.cdn_ranges().into_iter().flatten();
    assert_eq!(asked.filter(|range| range == head).count(), 2);
}

/// The head's first request slow but sound, its second refused with a 503:
/// the refusal is passed over and the first request's bytes are kept.
#[tokio::test]
async fn a_head_twin_refused_leaves_the_first_request_to_finish() {
    head_twins(
        Fault::Delay(Duration::from_secs(1)),
        Fault::Status(503),
        Duration::from_secs(5),
        Duration::from_millis(50),
    )
    .await;
}

/// The head's second request cut after its headers: the cut is passed
/// over and the first request's bytes are kept.
#[tokio::test]
async fn a_head_twin_cut_leaves_the_first_request_to_finish() {
    head_twins(
        Fault::Delay(Duration::from_secs(1)),
        Fault::Cut { after: 0 },
        Duration::from_secs(5),
        Duration::from_millis(50),
    )
    .await;
}

/// The head's first request goes quiet while its second is on its way: the
/// quiet one is dropped and the second's bytes are kept.
#[tokio::test]
async fn a_head_gone_quiet_leaves_its_twin_to_finish() {
    // The first is quiet from 2 s; the second, asked at 1.5 s, answers at
    // 2.5 s, half a second after the first went quiet and a second inside
    // its own quiet time.
    head_twins(
        Fault::Stall { after: 0 },
        Fault::Delay(Duration::from_secs(1)),
        Duration::from_secs(2),
        Duration::from_millis(1500),
    )
    .await;
}

/// The head is not asked again while another chunk of the window is still
/// under way, however long it has taken.
#[tokio::test]
async fn the_head_is_not_asked_again_while_another_chunk_is_under_way() {
    let file = body_of(LEN);
    let faults = vec![
        Rule::chunk(0, CHUNK, Fault::Delay(Duration::from_secs(3))).first(1),
        Rule::chunk(1, CHUNK, Fault::Delay(Duration::from_millis(1500))).first(1),
    ];
    let pair = HubPair::start(file.clone(), with_faults(faults)).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = NativeDownload {
        stall_after: Duration::from_secs(5),
        ranges: quick_head(),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };
    let head = chunks_from(0)[0].clone();
    let heads = || {
        let asked = pair.cdn_ranges().into_iter().flatten();
        asked.filter(|range| *range == head).count()
    };

    let while_chunk_one_runs = async {
        tokio::time::sleep(Duration::from_millis(600)).await;
        heads()
    };
    let (fetched, early) = tokio::join!(run(&req), while_chunk_one_runs);

    fetched.expect("the file arrives");
    assert_eq!(early, 1, "the head was asked again while chunk 1 ran");
    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(heads(), 2, "the head is asked again once chunk 1 is in");
}

/// A 503 to one range ends the pass, not the download: it reconnects once
/// and finishes.
#[tokio::test]
async fn a_503_to_a_range_reconnects_and_finishes() {
    let file = body_of(LEN);
    let failed = Rule::chunk(2, CHUNK, Fault::Status(503)).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![failed])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives after a reconnect");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(
        reconnects(&notes),
        ["connection lost, reconnecting (1 of 3)…"]
    );
}

/// A request that ends the pass while a chunk is being written leaves the
/// chunks finished behind it to be written too: the next pass starts after
/// them rather than asking for them again.
#[tokio::test]
async fn chunks_finished_behind_a_slow_write_are_kept_when_the_pass_ends() {
    let file = body_of(LEN);
    // Chunk 3 goes quiet at 1 s, while chunk 0 or 1 is still being written.
    let quiet = Rule::chunk(3, CHUNK, Fault::Stall { after: 100 }).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![quiet])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    slow_disk_for(&fx.dest, 3, Duration::from_millis(800));

    run(&ranged(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect("the file arrives after a reconnect");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    let ranges: Vec<String> = pair.cdn_ranges().into_iter().flatten().collect();
    for kept in &chunks_from(0)[..3] {
        let asked = ranges.iter().filter(|range| *range == kept).count();
        assert_eq!(asked, 1, "{kept} asked again: {ranges:?}");
    }
}

/// The last chunk's first request slow but sound, and its second met by a
/// lapse whose lookup finds the Hub serving other bytes: the file is not the
/// download's any more, so the pass ends there, and the first request is not
/// waited for.
#[tokio::test]
async fn other_bytes_met_by_the_heads_twin_end_the_download() {
    let new: Vec<u8> = body_of(LEN + 500).into_iter().rev().collect();
    let options = Options {
        change: Some((1, new.clone())),
        // The last chunk, so no chunk asked after the lapse can meet the
        // change in its stead.
        ..with_faults(vec![
            Rule::chunk(5, CHUNK, Fault::Delay(Duration::from_secs(2))).first(1),
            Rule::chunk(5, CHUNK, Fault::Lapse).first(1),
        ])
    };
    let pair = HubPair::start(body_of(LEN), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        stall_after: Duration::from_secs(5),
        ranges: quick_head(),
        notice: Some(notice),
        ..ranged(&url, &fx, None).checked(pair.sha256())
    };

    let refused = run(&req).await;

    assert!(
        matches!(&refused, Err(NativeError::OtherBytes { .. })),
        "{refused:?}"
    );
    assert!(!fx.dest.exists());
    assert_eq!(pair.resolves(), 2);
    let notes = notes.lock().unwrap().clone();
    assert!(
        notes.iter().all(|n| !n.contains("starting it over")),
        "{notes:?}"
    );
}

/// The head's first request slow but sound, and its second met by a lapse
/// whose lookup the Hub refuses for its rate limit: the refusal ends the
/// pass though the first request runs on, and is waited out as the Hub's,
/// not taken for a lost connection.
#[tokio::test]
async fn the_hubs_rate_limit_met_by_the_heads_twin_is_waited_out() {
    let file = body_of(LEN);
    let options = Options {
        refuse: Some((1..2, Refusal::Limited { t: 1 })),
        ..with_faults(vec![
            Rule::chunk(0, CHUNK, Fault::Delay(Duration::from_secs(2))).first(1),
            Rule::chunk(0, CHUNK, Fault::Lapse).first(1),
        ])
    };
    let pair = HubPair::start(file.clone(), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        stall_after: Duration::from_secs(5),
        ranges: quick_head(),
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives after the wait");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(reconnects(&notes), Vec::<String>::new());
    let notes = notes.lock().unwrap().clone();
    assert!(
        notes
            .iter()
            .any(|n| n.starts_with("waiting for Hugging Face's rate limit")),
        "{notes:?}"
    );
}

/// Both of the head's requests fail, the second refused (503) and then the
/// first gone quiet: the pass ends, one reconnect is counted, and the file
/// arrives.
#[tokio::test]
async fn both_of_the_heads_requests_failing_ends_the_pass() {
    let file = body_of(LEN);
    let faults = vec![
        Rule::chunk(0, CHUNK, Fault::Stall { after: 0 }).first(1),
        Rule::chunk(0, CHUNK, Fault::Status(503)).first(1),
    ];
    let pair = HubPair::start(file.clone(), with_faults(faults)).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        ranges: RangePlan {
            head_after: Duration::from_millis(300),
            ..plan()
        },
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives after a reconnect");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    let said = reconnects(&notes);
    assert_eq!(said.len(), 1, "{said:?}");
}

/// A cancel while the chunks finished behind an error are being written
/// stops them and ends the download cancelled: no reconnect follows, and
/// the part holds a prefix of the file.
#[tokio::test]
async fn a_cancel_while_finished_chunks_are_written_after_an_error_ends_it() {
    let file = body_of(LEN);
    // Chunk 3 goes quiet at 1 s, while chunk 0 or 1 is being written; the
    // chunks after are written from then until 2.4 s, and the cancel comes
    // at 2 s.
    let quiet = Rule::chunk(3, CHUNK, Fault::Stall { after: 100 }).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![quiet])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    slow_disk_for(&fx.dest, 3, Duration::from_millis(800));
    let cancel = CancellationToken::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        cancel: Some(cancel.clone()),
        notice: Some(notice),
        ..ranged(&url, &fx, Some(LEN)).checked(pair.sha256())
    };
    let cancel_during_the_writes = async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        cancel.cancel();
    };

    let (fetched, ()) = tokio::join!(run(&req), cancel_during_the_writes);

    let err = fetched.expect_err("the cancel ends it");
    assert!(matches!(err, NativeError::Cancelled), "got {err:?}");
    assert_eq!(reconnects(&notes), Vec::<String>::new());
    let part = std::fs::read(fx.part_of(&file)).unwrap();
    assert!(
        part.len() >= CHUNK && part.len().is_multiple_of(CHUNK),
        "{}",
        part.len()
    );
    assert_eq!(part, file[..part.len()]);
}
