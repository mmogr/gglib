//! The download against the stand-in Hub and CDN (`hub_pair.rs`), on two
//! origins: the signed address is asked for once, a reconnect goes straight
//! to it, and a lapsed one is looked up again once.
//!
//! The quiet time is a real second, as in `native_stall_tests.rs`: the
//! servers are real sockets, and a paused clock would run each connection's
//! quiet time out from under them.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::join_all;
use gglib_core::hub_limit::{HubBucket, HubGate};
use reqwest::StatusCode;

use super::{Address, Found};
use crate::executor::hub_pair::{Fault, HubPair, Options, Refusal, Rule};
use crate::executor::native::tests::{Fixture, body_of, request};
use crate::executor::native::{
    NativeDownload, NativeError, build_client, download_file, download_gated,
};

/// The quiet time the tests run with.
const QUIET: Duration = Duration::from_secs(1);

/// How long a download may take before it counts as hung, so one that
/// waits or loops for ever fails here.
const HUNG: Duration = Duration::from_secs(20);

/// The file's length.
const LEN: usize = 8192;

/// Bytes the first connection brings before it is cut.
const CUT: usize = 3000;

/// The first connection, which asks from byte 0, is cut after [`CUT`]
/// bytes, once.
fn cut_first() -> Rule {
    Rule::span(0..1, Fault::Cut { after: CUT }).first(1)
}

/// `fault` once, for the first request that asks from part-way through.
fn on_the_reconnect(fault: Fault) -> Rule {
    Rule::span(1..LEN, fault).first(1)
}

fn with_faults(faults: Vec<Rule>) -> Options {
    Options {
        faults,
        ..Options::default()
    }
}

fn quiet<'a>(url: &'a str, fx: &'a Fixture, size: Option<usize>) -> NativeDownload<'a> {
    NativeDownload {
        stall_after: QUIET,
        ..request(url, &fx.dest, size.map(|len| len as u64), None)
    }
}

/// Run `req` with a gate of its own, bounded by [`HUNG`].
async fn run(req: &NativeDownload<'_>) -> Result<(), NativeError> {
    tokio::time::timeout(HUNG, download_file(&build_client(), req))
        .await
        .expect("the download ends")
}

/// The reconnect's `Range`, after the cut.
fn from_cut() -> String {
    format!("bytes={CUT}-")
}

/// The file is fetched whole with one lookup, and checked against the
/// SHA-256 the lookup gave, not the CDN's `ETag` or address.
#[tokio::test]
async fn a_whole_file_is_looked_up_once_and_checked_against_the_linked_etag() {
    let file = body_of(LEN);
    let pair = HubPair::start(file.clone(), Options::default()).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();

    run(&quiet(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect("the file arrives");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.resolves(), 1);
    assert_eq!(pair.hub_count(), 1);
    assert_eq!(pair.cdn_ranges(), [None]);

    // A part of wrong bytes under the file's own name fails the check, and
    // the check names the digest.
    let fx = Fixture::new();
    std::fs::write(fx.part_of(&file), vec![0xff_u8; CUT]).unwrap();
    let err = run(&quiet(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect_err("wrong bytes are caught");
    match err {
        NativeError::ChecksumMismatch { expected, .. } => assert_eq!(expected, pair.sha256()),
        other => panic!("got {other:?}"),
    }
}

/// A cut connection's reconnect asks the remembered address for the rest,
/// and the Hub is not asked again.
#[tokio::test]
async fn a_reconnect_goes_straight_to_the_remembered_address() {
    let file = body_of(LEN);
    let pair = HubPair::start(file.clone(), with_faults(vec![cut_first()])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();

    run(&quiet(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect("the file arrives over a reconnect");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.cdn_ranges(), [None, Some(from_cut())]);
    assert_eq!(pair.resolves(), 1);
    assert_eq!(pair.hub_count(), 1);
}

/// An address that lapses part-way is looked up once more, and the
/// transfer carries on from the part at the fresh one.
#[tokio::test]
async fn a_lapsed_address_is_looked_up_once_and_the_transfer_carries_on() {
    let file = body_of(LEN);
    let faults = vec![cut_first(), on_the_reconnect(Fault::Lapse)];
    let pair = HubPair::start(file.clone(), with_faults(faults)).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();

    run(&quiet(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect("the file arrives from the fresh address");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.resolves(), 2);
    assert_eq!(
        pair.cdn_ranges(),
        [None, Some(from_cut()), Some(from_cut())]
    );
    let paths: Vec<_> = pair.cdn_seen().into_iter().map(|seen| seen.path).collect();
    assert_eq!(
        paths[0], paths[1],
        "the reconnect used the remembered address"
    );
    assert_ne!(paths[1], paths[2], "the rest came from the fresh address");
}

/// A fresh address refused too ends the download with the refusal, after
/// one more lookup and no more.
#[tokio::test]
async fn a_fresh_address_refused_too_fails_after_one_more_lookup() {
    let faults = vec![cut_first(), Rule::span(1..LEN, Fault::Lapse)];
    let pair = HubPair::start(body_of(LEN), with_faults(faults)).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();

    let err = run(&quiet(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect_err("a refused fresh address ends the download");

    assert!(
        matches!(err, NativeError::Http { status: 403, .. }),
        "got {err:?}"
    );
    assert_eq!(pair.resolves(), 2);
    assert_eq!(
        pair.cdn_ranges(),
        [None, Some(from_cut()), Some(from_cut())]
    );
    assert!(!fx.dest.exists());
}

/// The Hub's own refusal (a gated repository) is not a lapse: the download
/// fails at once, with no second lookup.
#[tokio::test]
async fn a_refusal_from_the_hub_is_not_taken_for_a_lapse() {
    let options = Options {
        refuse: Some((0..usize::MAX, Refusal::Status(401))),
        ..Options::default()
    };
    let pair = HubPair::start(body_of(LEN), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();

    let err = run(&quiet(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect_err("a gated repository ends the download");

    assert!(
        matches!(err, NativeError::Http { status: 401, .. }),
        "got {err:?}"
    );
    assert_eq!(pair.resolves(), 1);
    assert_eq!(pair.cdn_count(), 0);
}

/// A 429 from the CDN is not the Hub's rate limit: the gate stays open,
/// and the download reconnects as after a lost connection, and finishes.
#[tokio::test]
async fn a_429_from_the_cdn_leaves_the_hubs_gate_open() {
    let file = body_of(LEN);
    let faults = vec![
        cut_first(),
        // Long enough that a wait at the gate would outlast `HUNG`.
        on_the_reconnect(Fault::Limited { t: 300 }),
    ];
    let pair = HubPair::start(file.clone(), with_faults(faults)).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let notes = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&notes);
    let req = NativeDownload {
        notice: Some(Arc::new(move |note: &str| {
            sink.lock().unwrap().push(note.to_owned());
        })),
        ..quiet(&url, &fx, Some(LEN)).checked(pair.sha256())
    };
    let gate = HubGate::new();

    tokio::time::timeout(HUNG, download_gated(&build_client(), &req, &gate))
        .await
        .expect("the download is not held at the gate")
        .expect("the file arrives over a reconnect");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(
        gate.closed(HubBucket::Resolvers, tokio::time::Instant::now()),
        None
    );
    assert_eq!(pair.resolves(), 1);
    assert_eq!(
        pair.cdn_ranges(),
        [None, Some(from_cut()), Some(from_cut())]
    );
    let notes = notes.lock().unwrap().clone();
    assert!(
        notes
            .iter()
            .any(|n| n == "connection lost, reconnecting (2 of 3)…"),
        "{notes:?}"
    );
    assert!(notes.iter().all(|n| !n.contains("rate limit")), "{notes:?}");
}

/// The token goes to the Hub, and never to the CDN, on any connection.
#[tokio::test]
async fn the_token_goes_to_the_hub_and_never_to_the_cdn() {
    let file = body_of(LEN);
    let pair = HubPair::start(file.clone(), with_faults(vec![cut_first()])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = NativeDownload {
        token: Some("hf_secret"),
        ..quiet(&url, &fx, Some(LEN)).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    let hub = pair.hub_seen();
    assert_eq!(hub.len(), 1);
    assert!(hub.iter().all(|seen| seen.authorization));
    assert_eq!(pair.cdn_count(), 2);
    assert!(!pair.cdn_saw_authorization());
}

/// The file changed between the first lookup and the one after a lapse:
/// the Hub now names other bytes than the download's own SHA-256, so the
/// download is refused there, nothing of the new file taken and nothing
/// spliced, and the part of the file's own bytes is kept.
#[tokio::test]
async fn a_file_changed_by_the_lookup_after_a_lapse_is_refused() {
    let new: Vec<u8> = body_of(LEN + 500).into_iter().rev().collect();
    let options = Options {
        change: Some((1, new)),
        ..with_faults(vec![cut_first(), on_the_reconnect(Fault::Lapse)])
    };
    let file = body_of(LEN);
    let pair = HubPair::start(file.clone(), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();

    let refused = run(&quiet(&url, &fx, None).checked(pair.sha256())).await;

    assert!(
        matches!(&refused, Err(NativeError::OtherBytes { listed, .. }) if listed == pair.sha256()),
        "{refused:?}"
    );
    assert!(!fx.dest.exists(), "nothing spliced is published");
    assert_eq!(std::fs::read(fx.part_of(&file)).unwrap(), file[..CUT]);
    assert_eq!(pair.resolves(), 2);
    assert_eq!(
        pair.cdn_ranges(),
        [None, Some(from_cut())],
        "the old file's rest, refused for the lapse; nothing of the new file"
    );
}

/// Several ranges asked at once, all from a lapsed address, cause one
/// lookup between them, and each gets its bytes from the fresh address.
#[tokio::test]
async fn ranges_that_meet_a_lapse_together_look_it_up_once() {
    fn shared<T: Sync>(_: &T) {}

    let file = body_of(LEN);
    let pair = HubPair::start(file.clone(), Options::default()).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = quiet(&url, &fx, None).checked(pair.sha256());
    let (client, gate) = (build_client(), HubGate::new());
    let address = Address::new(&client, &req, &gate);
    shared(&address);

    let Found::There(there) = address.find(0).await.expect("the lookup answers") else {
        panic!("the file is on the CDN");
    };
    assert_eq!(there.digest.as_deref(), Some(pair.sha256()));
    assert_eq!(there.size, Some(LEN as u64));
    assert!(there.url.as_str().starts_with(pair.cdn_origin()));
    assert_eq!((pair.resolves(), pair.cdn_count()), (1, 0));

    pair.lapse();
    let asks = (0..8u64).map(|i| address.range(i * 1000, i * 1000 + 999));
    let answers = tokio::time::timeout(HUNG, join_all(asks))
        .await
        .expect("the ranges are answered");

    for (i, answer) in answers.into_iter().enumerate() {
        let answer = answer.expect("the range is answered");
        assert_eq!(answer.response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(answer.digest.as_deref(), Some(pair.sha256()));
        let start = i * 1000;
        let bytes = answer.response.bytes().await.unwrap();
        assert_eq!(bytes, file[start..start + 1000]);
    }
    assert_eq!(pair.resolves(), 2);
    assert_eq!(pair.cdn_count(), 16, "eight refused, eight answered");
}

/// A small file the Hub serves itself: it is walked to on every request,
/// with the token on each hop, and nothing goes to the CDN.
#[tokio::test]
async fn a_small_file_on_the_hub_is_walked_to_on_every_request() {
    let file = body_of(64);
    let options = Options {
        small_file: true,
        ..Options::default()
    };
    let pair = HubPair::start(file.clone(), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = NativeDownload {
        token: Some("hf_secret"),
        ..quiet(&url, &fx, Some(file.len())).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives");
    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!((pair.resolves(), pair.hub_count()), (1, 2));

    let (client, gate) = (build_client(), HubGate::new());
    let address = Address::new(&client, &req, &gate);
    let whole = address.open(0).await.expect("the Hub answers");
    assert_eq!(whole.response.bytes().await.unwrap(), file);
    let rest = address.open(10).await.expect("the Hub answers again");
    assert_eq!(rest.response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(rest.response.bytes().await.unwrap(), file[10..]);

    assert_eq!(pair.resolves(), 3, "each request walked from resolve/");
    assert_eq!(pair.hub_count(), 6);
    assert!(pair.hub_seen().iter().all(|seen| seen.authorization));
    assert_eq!(pair.cdn_count(), 0);
}

/// A sink for the row's notes, and what it has been sent.
fn noting() -> (crate::executor::NoticeCallback, Arc<Mutex<Vec<String>>>) {
    let notes = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&notes);
    let notice = Arc::new(move |note: &str| sink.lock().unwrap().push(note.to_owned()));
    (notice, notes)
}

/// A 429 from the CDN on the download's first request, before anything has
/// arrived, is asked again rather than ending the download, and the Hub's
/// gate stays open.
#[tokio::test]
async fn a_429_from_the_cdn_on_the_first_request_is_asked_again() {
    let file = body_of(LEN);
    let refused = Rule::span(0..1, Fault::Limited { t: 1 }).first(1);
    let pair = HubPair::start(file.clone(), with_faults(vec![refused])).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = quiet(&url, &fx, Some(LEN)).checked(pair.sha256());
    let gate = HubGate::new();

    tokio::time::timeout(HUNG, download_gated(&build_client(), &req, &gate))
        .await
        .expect("the download ends")
        .expect("the file arrives over a reconnect");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.resolves(), 1);
    assert_eq!(pair.cdn_ranges(), [None, None]);
    assert_eq!(
        gate.closed(HubBucket::Resolvers, tokio::time::Instant::now()),
        None
    );
}

/// A lapse whose lookup fails is looked up once: the caller that tried
/// gets the Hub's answer, and those that waited on it are refused rather
/// than each asking the Hub in turn.
#[tokio::test]
async fn callers_waiting_on_a_failed_lookup_are_refused_not_walked_again() {
    let options = Options {
        refuse: Some((1..usize::MAX, Refusal::Status(503))),
        ..Options::default()
    };
    let pair = HubPair::start(body_of(LEN), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = quiet(&url, &fx, None).checked(pair.sha256());
    let (client, gate) = (build_client(), HubGate::new());
    let address = Address::new(&client, &req, &gate);
    let Found::There(_) = address.find(0).await.unwrap() else {
        panic!("the file is on the CDN");
    };

    pair.lapse();
    let asks = (0..8u64).map(|i| address.range(i * 1000, i * 1000 + 999));
    let answers = tokio::time::timeout(HUNG, join_all(asks))
        .await
        .expect("the ranges are answered");

    let mut statuses = Vec::new();
    let mut refused = 0;
    for answer in answers {
        match answer {
            Ok(answer) => statuses.push(answer.response.status()),
            Err(NativeError::Network(why)) => {
                assert_eq!(
                    why,
                    "the file's address lapsed and could not be looked up again"
                );
                refused += 1;
            }
            Err(other) => panic!("got {other:?}"),
        }
    }
    assert_eq!(statuses, [StatusCode::SERVICE_UNAVAILABLE]);
    assert_eq!(refused, 7);
    assert_eq!(pair.resolves(), 2);
}

/// A range is asked only of a remembered address: with none, it is
/// refused and nothing is sent, on another origin or on the asked one.
#[tokio::test]
async fn a_range_with_no_address_remembered_sends_nothing() {
    let pair = HubPair::start(body_of(LEN), Options::default()).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = quiet(&url, &fx, None).checked(pair.sha256());
    let (client, gate) = (build_client(), HubGate::new());
    let address = Address::new(&client, &req, &gate);
    let err = address.range(0, 99).await.err().expect("refused");
    assert!(matches!(err, NativeError::Network(_)), "got {err:?}");
    assert_eq!((pair.hub_count(), pair.cdn_count()), (0, 0));

    let small = Options {
        small_file: true,
        ..Options::default()
    };
    let pair = HubPair::start(body_of(64), small).await;
    let url = pair.resolve_url();
    let req = quiet(&url, &fx, None).checked(pair.sha256());
    let address = Address::new(&client, &req, &gate);
    address.open(0).await.expect("the Hub answers");
    let err = address.range(0, 9).await.err().expect("refused");
    assert!(matches!(err, NativeError::Network(_)), "got {err:?}");
    assert_eq!(pair.hub_count(), 2, "only the walk of the open");
}

/// The Hub's answer closes its allowance; the reconnect after a cut goes
/// to the remembered address at once, not after the gate's five minutes.
#[tokio::test]
async fn a_reconnect_to_the_remembered_address_does_not_wait_at_the_gate() {
    let file = body_of(LEN);
    let options = Options {
        rate_limit: Some("\"resolvers\";r=0;t=300".to_owned()),
        ..with_faults(vec![cut_first()])
    };
    let pair = HubPair::start(file.clone(), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let req = quiet(&url, &fx, Some(LEN)).checked(pair.sha256());
    let gate = HubGate::new();

    tokio::time::timeout(HUNG, download_gated(&build_client(), &req, &gate))
        .await
        .expect("the reconnect does not wait at the gate")
        .expect("the file arrives");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert!(
        gate.closed(HubBucket::Resolvers, tokio::time::Instant::now())
            .is_some()
    );
    assert_eq!(pair.cdn_ranges(), [None, Some(from_cut())]);
}

/// The lookup after a lapse states another size for the file, its CDN
/// the same: the size each connection is checked by is the lookup's, so
/// the file is started over once, as a changed one is.
#[tokio::test]
async fn a_size_the_lookup_after_a_lapse_changes_starts_the_file_over() {
    let file = body_of(LEN);
    let options = Options {
        linked_size: Some((1, LEN as u64 + 1)),
        ..with_faults(vec![cut_first(), on_the_reconnect(Fault::Lapse)])
    };
    let pair = HubPair::start(file.clone(), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();
    let (notice, notes) = noting();
    let req = NativeDownload {
        notice: Some(notice),
        ..quiet(&url, &fx, None).checked(pair.sha256())
    };

    run(&req).await.expect("the file arrives");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.resolves(), 2);
    assert_eq!(
        pair.cdn_ranges(),
        [None, Some(from_cut()), Some(from_cut()), None]
    );
    let notes = notes.lock().unwrap().clone();
    let said = format!(
        "the file on the server is now {} bytes, not {LEN}; starting it over…",
        LEN + 1
    );
    assert!(notes.contains(&said), "{notes:?}");
}

/// A 401 from the remembered address is a lapse as a 403 is.
#[tokio::test]
async fn a_401_from_the_cdn_is_a_lapse_too() {
    let file = body_of(LEN);
    let faults = vec![cut_first(), on_the_reconnect(Fault::Status(401))];
    let pair = HubPair::start(file.clone(), with_faults(faults)).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();

    run(&quiet(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect("the file arrives from a fresh address");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), file);
    assert_eq!(pair.resolves(), 2);
}

/// The Hub refuses the lookup after a lapse: the download fails with its
/// refusal after two lookups, and the Hub is not asked a third time.
#[tokio::test]
async fn a_refusal_from_the_hub_after_a_lapse_fails_the_download() {
    let options = Options {
        refuse: Some((1..2, Refusal::Status(401))),
        ..with_faults(vec![cut_first(), on_the_reconnect(Fault::Lapse)])
    };
    let pair = HubPair::start(body_of(LEN), options).await;
    let url = pair.resolve_url();
    let fx = Fixture::new();

    let err = run(&quiet(&url, &fx, Some(LEN)).checked(pair.sha256()))
        .await
        .expect_err("the Hub's refusal ends the download");

    assert!(
        matches!(err, NativeError::Http { status: 401, .. }),
        "got {err:?}"
    );
    assert_eq!(pair.resolves(), 2);
    assert_eq!(pair.cdn_ranges(), [None, Some(from_cut())]);
}
