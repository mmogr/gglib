//! The stand-in Hub and CDN, driven with the downloader's own client, which
//! follows no redirect by itself.

use std::time::{Duration, Instant};

use futures_util::future::join_all;
use reqwest::header::{
    ACCEPT_RANGES, AUTHORIZATION, CONTENT_LENGTH, CONTENT_RANGE, ETAG, LOCATION, RANGE, RETRY_AFTER,
};
use reqwest::{Response, StatusCode};
use sha2::{Digest, Sha256};

use super::{COMMIT, Fault, HubPair, Options, Refusal, Rule, Seen, hex};

/// Bytes that differ from their neighbours, so a misplaced slice shows.
fn body(len: usize) -> Vec<u8> {
    (0..len).map(|i| u8::try_from(i % 251).unwrap()).collect()
}

/// Long enough for any answer here; a broken rule fails at this instead of
/// hanging the test. It covers the body as well as the head.
const GUARD: Duration = Duration::from_secs(5);

async fn get(url: &str, range: Option<&str>) -> Response {
    let mut request = super::super::native::build_client().get(url).timeout(GUARD);
    if let Some(range) = range {
        request = request.header(RANGE, range);
    }
    request.send().await.expect("the pair answers")
}

fn header(response: &Response, name: impl reqwest::header::AsHeaderName) -> &str {
    response
        .headers()
        .get(name)
        .expect("header present")
        .to_str()
        .unwrap()
}

/// Read the body as it arrives, until it ends or fails.
async fn read_all(mut response: Response) -> (Vec<u8>, Option<reqwest::Error>) {
    let mut got = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => got.extend_from_slice(&chunk),
            Ok(None) => return (got, None),
            Err(error) => return (got, Some(error)),
        }
    }
}

/// Ask the Hub for the file and hand back the CDN address it gives.
async fn lookup(pair: &HubPair) -> String {
    let response = get(&pair.resolve_url(), None).await;
    assert_eq!(response.status(), StatusCode::FOUND);
    header(&response, LOCATION).to_owned()
}

#[tokio::test]
async fn sixteen_ranges_asked_at_once_each_get_their_bytes() {
    let file = body(16_000 + 7);
    let pair = HubPair::start(file.clone(), Options::default()).await;
    let address = lookup(&pair).await;
    // Asked last chunk first, so a server answering by arrival would fail.
    let asks = (0..16usize).rev().map(|i| {
        let (address, file) = (&address, &file);
        async move {
            let start = i * 1000;
            let range = if i == 15 {
                format!("bytes={start}-")
            } else {
                format!("bytes={start}-{}", start + 999)
            };
            let response = get(address, Some(&range)).await;
            assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
            let end = if i == 15 { file.len() - 1 } else { start + 999 };
            assert_eq!(
                header(&response, CONTENT_RANGE),
                format!("bytes {start}-{end}/{}", file.len())
            );
            assert_eq!(response.bytes().await.unwrap(), file[start..=end]);
        }
    });
    join_all(asks).await;
    assert_eq!(pair.cdn_count(), 16);
    assert!(pair.cdn_ranges().iter().all(Option::is_some));
}

#[tokio::test]
async fn whole_body_open_range_and_past_the_end() {
    let file = body(500);
    let pair = HubPair::start(file.clone(), Options::default()).await;
    let address = lookup(&pair).await;

    let whole = get(&address, None).await;
    assert_eq!(whole.status(), StatusCode::OK);
    assert!(whole.headers().get(CONTENT_RANGE).is_none());
    assert_eq!(header(&whole, ACCEPT_RANGES), "bytes");
    assert_eq!(whole.bytes().await.unwrap(), file);

    let rest = get(&address, Some("bytes=120-")).await;
    assert_eq!(rest.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(header(&rest, CONTENT_RANGE), "bytes 120-499/500");
    assert_eq!(header(&rest, ACCEPT_RANGES), "bytes");
    assert_eq!(rest.bytes().await.unwrap(), file[120..]);

    // The real CDN's 416 carries nothing but its empty length.
    let past = get(&address, Some("bytes=500-")).await;
    assert_eq!(past.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert!(past.headers().get(CONTENT_RANGE).is_none());
    assert_eq!(header(&past, CONTENT_LENGTH), "0");
}

#[tokio::test]
async fn resolve_redirects_to_a_fresh_signed_address_on_the_cdn() {
    let file = body(300);
    let pair = HubPair::start(file.clone(), Options::default()).await;
    assert_ne!(pair.hub_origin(), pair.cdn_origin());

    let response = get(&pair.resolve_url(), None).await;
    assert_eq!(response.status(), StatusCode::FOUND);
    assert_eq!(
        header(&response, "x-linked-etag"),
        format!("\"{}\"", hex(&Sha256::digest(&file)))
    );
    assert_eq!(pair.sha256(), hex(&Sha256::digest(&file)));
    assert_eq!(header(&response, "x-linked-size"), "300");
    assert_eq!(header(&response, CONTENT_LENGTH), "0");
    let first = header(&response, LOCATION).to_owned();
    assert!(
        first.starts_with(&format!("{}/", pair.cdn_origin())),
        "{first}"
    );
    assert_eq!(header(&response, ACCEPT_RANGES), "bytes");
    // The path names a stand-in Xet hash, shaped like the digest and not it.
    let xet = first
        .strip_prefix(&format!("{}/xet/", pair.cdn_origin()))
        .and_then(|rest| rest.split_once('?'))
        .map(|(xet, _)| xet.to_owned())
        .expect("a /xet/<hash>?<signature> address");
    assert_eq!(xet.len(), 64);
    assert!(xet.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(xet, pair.sha256());
    assert!(!first.contains(pair.sha256()), "{first}");

    let second = lookup(&pair).await;
    assert_ne!(first, second);
    for address in [first, second] {
        let answer = get(&address, None).await;
        assert_eq!(header(&answer, ETAG), format!("\"{xet}\""));
        assert_eq!(answer.bytes().await.unwrap(), file);
    }
    assert_eq!(pair.resolves(), 2);
}

#[tokio::test]
async fn small_file_is_served_by_the_hub_itself() {
    let file = body(64);
    let options = Options {
        small_file: true,
        ..Options::default()
    };
    let pair = HubPair::start(file.clone(), options).await;

    let response = get(&pair.resolve_url(), None).await;
    assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
    let etag = header(&response, "x-linked-etag")
        .trim_matches('"')
        .to_owned();
    assert_eq!(etag.len(), 40);
    assert!(etag.bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(!pair.sha256().starts_with(&etag));
    assert_eq!(header(&response, "x-linked-size"), "64");
    let location = header(&response, LOCATION).to_owned();
    assert!(location.starts_with('/'), "{location}");
    assert!(location.contains('?'), "{location}");

    let address = format!("{}{location}", pair.hub_origin());
    let whole = get(&address, None).await;
    assert_eq!(whole.status(), StatusCode::OK);
    assert_eq!(whole.bytes().await.unwrap(), file);
    let part = get(&address, Some("bytes=3-9")).await;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(header(&part, CONTENT_RANGE), "bytes 3-9/64");
    assert_eq!(part.bytes().await.unwrap(), file[3..=9]);
    assert_eq!(pair.cdn_count(), 0);
    assert_eq!(pair.hub_count(), 3);
}

#[tokio::test]
async fn the_hub_refuses_as_told_and_names_its_rate_limit() {
    let options = Options {
        refuse: Some((1..3, Refusal::Limited { t: 7 })),
        rate_limit: Some("\"resolvers\";r=2999;t=300".to_owned()),
        ..Options::default()
    };
    let pair = HubPair::start(body(10), options).await;
    // The first lookup is let through, the next two refused.
    assert_eq!(
        get(&pair.resolve_url(), None).await.status(),
        StatusCode::FOUND
    );
    for _ in 0..2 {
        let refused = get(&pair.resolve_url(), None).await;
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(header(&refused, "ratelimit"), "\"resolvers\";r=0;t=7");
        assert_eq!(header(&refused, RETRY_AFTER), "7");
    }
    let answered = get(&pair.resolve_url(), None).await;
    assert_eq!(answered.status(), StatusCode::FOUND);
    assert_eq!(header(&answered, "ratelimit"), "\"resolvers\";r=2999;t=300");

    let gated = Options {
        refuse: Some((0..usize::MAX, Refusal::Status(401))),
        ..Options::default()
    };
    let pair = HubPair::start(body(10), gated).await;
    for _ in 0..2 {
        let refused = get(&pair.resolve_url(), None).await;
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
        assert!(!refused.text().await.unwrap().is_empty());
    }
    assert_eq!(pair.cdn_count(), 0);
}

#[tokio::test]
async fn the_file_changes_from_the_nth_lookup() {
    let (old, new) = (body(100), body(130).into_iter().rev().collect::<Vec<_>>());
    let options = Options {
        change: Some((1, new.clone())),
        ..Options::default()
    };
    let pair = HubPair::start(old.clone(), options).await;

    let before = lookup(&pair).await;
    let response = get(&pair.resolve_url(), None).await;
    assert_eq!(
        header(&response, "x-linked-etag"),
        format!("\"{}\"", hex(&Sha256::digest(&new)))
    );
    assert_eq!(header(&response, "x-linked-size"), "130");
    let after = header(&response, LOCATION).to_owned();
    // The change holds for every lookup after it, not only the n-th.
    let later = get(&pair.resolve_url(), None).await;
    assert_eq!(
        header(&later, "x-linked-etag"),
        format!("\"{}\"", hex(&Sha256::digest(&new)))
    );
    assert_eq!(header(&later, "x-linked-size"), "130");

    assert_eq!(get(&before, None).await.bytes().await.unwrap(), old);
    let part = get(&after, Some("bytes=100-")).await;
    assert_eq!(header(&part, CONTENT_RANGE), "bytes 100-129/130");
    assert_eq!(part.bytes().await.unwrap(), new[100..]);
}

/// `main` holds the commit's bytes until the repository gains a commit that
/// changes the file; then each revision answers with its own bytes, and a
/// revision the pair does not hold is not found.
#[tokio::test]
async fn each_revision_is_answered_with_its_own_bytes() {
    let (at_commit, at_main) = (body(100), body(120).into_iter().rev().collect::<Vec<_>>());
    let same = HubPair::start(at_commit.clone(), Options::default()).await;
    let moved = HubPair::start(
        at_commit.clone(),
        Options {
            main: Some(at_main.clone()),
            ..Options::default()
        },
    )
    .await;

    for (pair, main_bytes) in [(&same, &at_commit), (&moved, &at_main)] {
        for (revision, bytes) in [(COMMIT, &at_commit), ("main", main_bytes)] {
            let response = get(&pair.resolve_url_at(revision), None).await;
            assert_eq!(response.status(), StatusCode::FOUND, "{revision}");
            assert_eq!(
                header(&response, "x-linked-etag"),
                format!("\"{}\"", hex(&Sha256::digest(bytes)))
            );
            let address = header(&response, LOCATION).to_owned();
            assert_eq!(get(&address, None).await.bytes().await.unwrap(), **bytes);
        }
    }
    assert_eq!(moved.sha256(), hex(&Sha256::digest(&at_commit)));
    assert_eq!(moved.main_sha256(), hex(&Sha256::digest(&at_main)));
    assert_eq!(same.main_sha256(), same.sha256());
    let elsewhere = get(&same.resolve_url_at("v1.0"), None).await;
    assert_eq!(elsewhere.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_slow_chunk_waits_before_its_first_byte() {
    let delay = Duration::from_millis(60);
    let options = Options {
        faults: vec![Rule::chunk(1, 100, Fault::Delay(delay))],
        ..Options::default()
    };
    let file = body(300);
    let pair = HubPair::start(file.clone(), options).await;
    let address = lookup(&pair).await;

    let began = Instant::now();
    let response = get(&address, Some("bytes=100-199")).await;
    assert!(began.elapsed() >= delay);
    assert_eq!(response.bytes().await.unwrap(), file[100..200]);
}

#[tokio::test]
async fn a_stalled_chunk_sends_part_then_nothing_the_first_time() {
    let rule = Rule::chunk(2, 100, Fault::Stall { after: 10 }).first(1);
    let file = body(300);
    let pair = HubPair::start(
        file.clone(),
        Options {
            faults: vec![rule],
            ..Options::default()
        },
    )
    .await;
    let address = lookup(&pair).await;

    let mut stalled = get(&address, Some("bytes=200-299")).await;
    assert_eq!(stalled.status(), StatusCode::PARTIAL_CONTENT);
    let mut got = Vec::new();
    while got.len() < 10 {
        got.extend_from_slice(&stalled.chunk().await.unwrap().expect("part of the body"));
    }
    assert_eq!(got, file[200..210]);
    let more = tokio::time::timeout(Duration::from_millis(80), stalled.chunk()).await;
    assert!(more.is_err(), "the stalled answer sent more");

    let retry = get(&address, Some("bytes=210-299")).await;
    assert_eq!(retry.bytes().await.unwrap(), file[210..300]);
}

#[tokio::test]
async fn a_cut_chunk_drops_part_way_until_its_turns_run_out() {
    let rule = Rule::chunk(0, 100, Fault::Cut { after: 30 }).first(2);
    let file = body(300);
    let pair = HubPair::start(
        file.clone(),
        Options {
            faults: vec![rule],
            ..Options::default()
        },
    )
    .await;
    let address = lookup(&pair).await;

    let (got, error) = read_all(get(&address, Some("bytes=0-99")).await).await;
    assert_eq!(got, file[..30]);
    let error = error.expect("the cut ends the body in an error");
    assert!(!error.is_timeout(), "a stall, not a cut: {error}");
    // A retry from part-way through the chunk is the same rule's.
    let (got, error) = read_all(get(&address, Some("bytes=30-99")).await).await;
    assert_eq!(got, file[30..60]);
    assert!(!error.expect("cut again").is_timeout());
    // Another chunk is untouched meanwhile.
    assert_eq!(
        get(&address, Some("bytes=100-199"))
            .await
            .bytes()
            .await
            .unwrap(),
        file[100..200]
    );
    assert_eq!(
        get(&address, Some("bytes=30-99"))
            .await
            .bytes()
            .await
            .unwrap(),
        file[30..100]
    );
}

#[tokio::test]
async fn a_limited_chunk_is_refused_and_another_ignores_its_range() {
    let faults = vec![
        Rule::span(0..50, Fault::Limited { t: 3 }),
        Rule::span(50..100, Fault::IgnoreRange),
    ];
    let file = body(100);
    let pair = HubPair::start(
        file.clone(),
        Options {
            faults,
            ..Options::default()
        },
    )
    .await;
    let address = lookup(&pair).await;

    let limited = get(&address, Some("bytes=10-20")).await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(header(&limited, RETRY_AFTER), "3");

    let whole = get(&address, Some("bytes=60-")).await;
    assert_eq!(whole.status(), StatusCode::OK);
    assert!(whole.headers().get(ACCEPT_RANGES).is_none());
    assert_eq!(whole.bytes().await.unwrap(), file);
}

#[tokio::test]
async fn a_chunk_refused_with_a_status_is_served_once_its_turns_run_out() {
    let rule = Rule::chunk(0, 100, Fault::Status(401)).first(1);
    let file = body(200);
    let options = Options {
        faults: vec![rule],
        ..Options::default()
    };
    let pair = HubPair::start(file.clone(), options).await;
    let address = lookup(&pair).await;

    let refused = get(&address, Some("bytes=0-99")).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert!(!refused.text().await.unwrap().is_empty());
    let served = get(&address, Some("bytes=0-99")).await;
    assert_eq!(served.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(served.bytes().await.unwrap(), file[..100]);
}

#[tokio::test]
async fn a_lapse_fault_lapses_every_address_at_its_chunk() {
    let rule = Rule::chunk(1, 100, Fault::Lapse).first(1);
    let file = body(200);
    let options = Options {
        faults: vec![rule],
        ..Options::default()
    };
    let pair = HubPair::start(file.clone(), options).await;
    let (old, other) = (lookup(&pair).await, lookup(&pair).await);
    assert_eq!(
        get(&old, Some("bytes=0-99")).await.status(),
        StatusCode::PARTIAL_CONTENT
    );

    let lapsed = get(&old, Some("bytes=100-199")).await;
    assert_eq!(lapsed.status(), StatusCode::FORBIDDEN);
    assert!(!lapsed.text().await.unwrap().is_empty());
    // Every address given before the lapse stays refused.
    for address in [&old, &other] {
        let refused = get(address, Some("bytes=0-99")).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    }

    let fresh = lookup(&pair).await;
    assert_eq!(
        get(&fresh, Some("bytes=100-199"))
            .await
            .bytes()
            .await
            .unwrap(),
        file[100..]
    );
}

#[tokio::test]
async fn a_lapsed_address_is_refused_and_a_fresh_one_works() {
    let file = body(50);
    let pair = HubPair::start(file.clone(), Options::default()).await;
    let old = lookup(&pair).await;
    assert_eq!(get(&old, None).await.status(), StatusCode::OK);

    pair.lapse();
    let refused = get(&old, None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert!(!refused.text().await.unwrap().is_empty());

    let fresh = lookup(&pair).await;
    assert_eq!(get(&fresh, None).await.bytes().await.unwrap(), file);
}

#[tokio::test]
async fn the_record_shows_path_range_and_authorization_per_server() {
    let pair = HubPair::start(body(50), Options::default()).await;
    // A connection closed before its request is neither recorded nor the
    // end of the server.
    let hub = pair.hub_origin().strip_prefix("http://").unwrap();
    drop(tokio::net::TcpStream::connect(hub).await.unwrap());
    let client = super::super::native::build_client();
    let response = client
        .get(pair.resolve_url())
        .header(AUTHORIZATION, "Bearer hf_x")
        .timeout(GUARD)
        .send()
        .await
        .unwrap();
    let address = header(&response, LOCATION).to_owned();
    get(&address, Some("bytes=0-9")).await;

    let path = format!("/owner/repo/resolve/{COMMIT}/model.gguf");
    assert_eq!(
        pair.hub_seen(),
        [Seen {
            path,
            range: None,
            authorization: true
        }]
    );
    let on_cdn = address.strip_prefix(pair.cdn_origin()).unwrap().to_owned();
    assert_eq!(
        pair.cdn_seen(),
        [Seen {
            path: on_cdn,
            range: Some("bytes=0-9".to_owned()),
            authorization: false
        }]
    );
    assert!(!pair.cdn_saw_authorization());

    client
        .get(&address)
        .header(AUTHORIZATION, "Bearer hf_x")
        .timeout(GUARD)
        .send()
        .await
        .unwrap();
    assert!(pair.cdn_saw_authorization());
    assert_eq!(
        (pair.hub_count(), pair.cdn_count(), pair.resolves()),
        (1, 2, 1)
    );
}
