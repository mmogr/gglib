//! How [`download_file`] brings one file into place and counts it: a file
//! on disk kept when its bytes are the plan's, replaced when they are not,
//! a part carried on from only when it holds the same bytes, and every
//! byte checked against the plan's SHA-256.

use std::sync::Mutex;

use super::hub_pair::{HubPair, Options};
use super::native::tests::{Reply, TestServer, body_of, sha256_of};
use super::*;

type Seen = Arc<Mutex<Vec<FileProgress>>>;

/// The gate the plans keep the Hub's rate limit in: never closed here.
static GATE: std::sync::LazyLock<HubGate> = std::sync::LazyLock::new(HubGate::new);

/// An address nothing is fetched from.
const NO_URL: &str = "http://unused.invalid/model.gguf";

/// The commit every plan here is at.
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// A plan for `model.gguf` in `dir`, of `size` bytes hashing to `sha256`,
/// and everything it reports.
fn plan<'a>(dir: &'a Path, size: u64, sha256: &'a str) -> (DownloadPlan<'a>, Seen) {
    let seen = Seen::default();
    let sink = Arc::clone(&seen);
    let plan = DownloadPlan {
        repo_id: "owner/repo",
        revision: COMMIT,
        destination: dir,
        file: "model.gguf",
        token: None,
        progress: Some(Arc::new(move |p| sink.lock().unwrap().push(p))),
        notice: None,
        size,
        sha256,
        cancel: None,
        gate: &GATE,
        connections: 1,
        replace_guard: None,
    };
    (plan, seen)
}

const fn progress(bytes: u64, wire: u64, size: u64) -> FileProgress {
    FileProgress {
        bytes,
        wire,
        size: Some(size),
    }
}

/// `len` bytes other than [`body_of`]'s of the same length.
fn other_bytes(len: usize) -> Vec<u8> {
    body_of(len).into_iter().map(|b| b ^ 0x5a).collect()
}

/// The files left in `dir`, sorted.
fn left(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// A file on disk whose bytes hash to the plan's SHA-256 is kept as it is,
/// with nothing asked of the Hub: it is complete at its length, none of it
/// received, and the row said it was being checked.
#[tokio::test]
async fn a_file_on_disk_of_the_plans_bytes_is_adopted() {
    let dir = tempfile::tempdir().expect("tempdir");
    let body = body_of(640);
    let sha256 = sha256_of(&body);
    std::fs::write(dir.path().join("model.gguf"), &body).unwrap();
    let (mut plan, seen) = plan(dir.path(), 640, &sha256);
    let notes = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&notes);
    plan.notice = Some(Arc::new(move |note: &str| {
        sink.lock().unwrap().push(note.to_owned());
    }));

    let landed = download_file(&plan, NO_URL)
        .await
        .expect("nothing to fetch");

    assert_eq!(landed, Landed::Adopted);
    assert_eq!(*seen.lock().unwrap(), [progress(640, 0, 640)]);
    assert_eq!(
        *notes.lock().unwrap(),
        ["checking the 640 B already on disk…"]
    );
}

/// A file on disk of other bytes, of the same length, is fetched again and
/// replaced. It stays in place, as it was, until the verified copy is
/// renamed over it: never absent.
#[tokio::test]
async fn a_file_on_disk_of_other_bytes_is_replaced_and_never_absent() {
    let body = body_of(4096);
    let sha256 = sha256_of(&body);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: None,
    }])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("model.gguf");
    let old = other_bytes(4096);
    std::fs::write(&dest, &old).unwrap();
    let (mut plan, _) = plan(dir.path(), 4096, &sha256);
    let while_fetching = Arc::new(Mutex::new(Vec::new()));
    let (sink, watched) = (Arc::clone(&while_fetching), dest.clone());
    plan.progress = Some(Arc::new(move |p: FileProgress| {
        if p.bytes < 4096 {
            sink.lock().unwrap().push(std::fs::read(&watched).ok());
        }
    }));

    let landed = download_file(&plan, &server.url())
        .await
        .expect("the file is fetched");

    assert_eq!(landed, Landed::Fetched);
    assert_eq!(std::fs::read(&dest).unwrap(), body);
    let seen = while_fetching.lock().unwrap().clone();
    assert!(!seen.is_empty());
    assert!(
        seen.iter()
            .all(|on_disk| on_disk.as_deref() == Some(old.as_slice())),
        "the old file stays whole until the new one replaces it"
    );
    assert_eq!(left(dir.path()), ["model.gguf"]);
}

/// A fetch that dies part-way leaves the file it was replacing where it
/// was: the new bytes go beside it until they are complete.
#[tokio::test]
async fn a_fetch_over_a_file_that_fails_keeps_the_old_file() {
    let server = TestServer::start(vec![
        Reply::Truncated {
            body: body_of(4096),
            limit: 1000,
        },
        Reply::Status(503),
    ])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("model.gguf");
    std::fs::write(&dest, [7_u8; 640]).unwrap();
    let sha256 = sha256_of(&body_of(4096));
    let (plan, _) = plan(dir.path(), 4096, &sha256);

    download_file(&plan, &server.url())
        .await
        .expect_err("the transfer was cut short");

    assert_eq!(std::fs::read(&dest).unwrap(), [7_u8; 640]);
}

/// A part of other bytes is never carried on from, under the name of no
/// SHA-256 or of another: each goes, and the file is fetched from its
/// start.
#[tokio::test]
async fn a_part_of_other_bytes_is_not_carried_on_from() {
    let body = body_of(4096);
    let sha256 = sha256_of(&body);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: None,
    }])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let other = other_bytes(4096);
    std::fs::write(dir.path().join("model.gguf.part"), &other[..1000]).unwrap();
    let elsewhere = format!("model.gguf.{}.part", &sha256_of(&other)[..16]);
    std::fs::write(dir.path().join(&elsewhere), &other[..2000]).unwrap();
    let (plan, _) = plan(dir.path(), 4096, &sha256);

    download_file(&plan, &server.url())
        .await
        .expect("the file is fetched");

    assert_eq!(std::fs::read(dir.path().join("model.gguf")).unwrap(), body);
    assert_eq!(server.ranges(), [None], "asked from its start");
    assert_eq!(left(dir.path()), ["model.gguf"]);
}

/// A part of the same bytes is carried on from, whatever commit it was
/// fetched at: a repository that gained a commit which left the file alone
/// gives it the same SHA-256, so its part.
#[tokio::test]
async fn a_part_of_the_same_bytes_is_carried_on_across_a_commit() {
    let body = body_of(4096);
    let sha256 = sha256_of(&body);
    let later = "fedcba9876543210fedcba9876543210fedcba98";
    let server = TestServer::start(vec![Reply::Revisions(vec![(
        later.to_owned(),
        body.clone(),
    )])])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let part = format!("model.gguf.{}.part", &sha256[..16]);
    std::fs::write(dir.path().join(&part), &body[..1500]).unwrap();
    let (mut plan, _) = plan(dir.path(), 4096, &sha256);
    plan.revision = later;

    download_file(&plan, &server.resolve_url_at(later))
        .await
        .expect("the file is fetched");

    assert_eq!(std::fs::read(dir.path().join("model.gguf")).unwrap(), body);
    assert_eq!(server.ranges(), [Some("bytes=1500-".to_owned())]);
    assert_eq!(left(dir.path()), ["model.gguf"]);
}

/// A part already whole and verified, left by a fetch whose rename did not
/// happen, is put in place by the rename alone, with nothing asked.
#[tokio::test]
async fn a_whole_verified_part_is_put_in_place_with_nothing_asked() {
    let body = body_of(4096);
    let sha256 = sha256_of(&body);
    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("model.gguf");
    std::fs::write(&dest, other_bytes(4096)).unwrap();
    let part = format!("model.gguf.{}.part", &sha256[..16]);
    std::fs::write(dir.path().join(&part), &body).unwrap();
    let (plan, _) = plan(dir.path(), 4096, &sha256);

    let landed = download_file(&plan, NO_URL)
        .await
        .expect("the part is put in place");

    assert_eq!(landed, Landed::Fetched);
    assert_eq!(std::fs::read(&dest).unwrap(), body);
    assert_eq!(left(dir.path()), ["model.gguf"]);
}

/// A transfer whose bytes are not the plan's fails as an integrity error
/// and puts nothing in place, also when the answer gives no digest of its
/// own.
#[tokio::test]
async fn bytes_other_than_the_plans_fail_though_no_digest_is_given() {
    let sha256 = sha256_of(&body_of(4096));
    let server = TestServer::start(vec![Reply::File {
        body: other_bytes(4096),
        etag: None,
    }])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let (plan, _) = plan(dir.path(), 4096, &sha256);

    let failed = download_file(&plan, &server.url()).await;

    assert!(
        matches!(failed, Err(DownloadError::IntegrityFailed { .. })),
        "{failed:?}"
    );
    assert!(!dir.path().join("model.gguf").exists());
    assert_eq!(left(dir.path()), Vec::<String>::new(), "the bad part goes");
}

/// The Hub naming other bytes for the file than the plan's SHA-256, on the
/// redirect to its CDN, refuses the transfer before a byte: nothing is
/// asked of the CDN, and the error names the file and the commit.
#[tokio::test]
async fn a_differing_digest_from_the_hub_is_refused_before_a_byte() {
    let pair = HubPair::start(body_of(4096), Options::default()).await;
    let listed = sha256_of(&other_bytes(4096));
    let dir = tempfile::tempdir().expect("tempdir");
    let (plan, _) = plan(dir.path(), 4096, &listed);

    let refused = download_file(&plan, &pair.resolve_url()).await;

    let Err(error @ DownloadError::IntegrityFailed { .. }) = refused else {
        panic!("an integrity error, not {refused:?}");
    };
    let said = error.to_string();
    assert!(
        said.contains("Hugging Face gives other bytes for model.gguf at commit 0123456789abcdef"),
        "{said}"
    );
    assert_eq!(pair.cdn_count(), 0, "no byte was asked of the CDN");
    assert_eq!(left(dir.path()), Vec::<String>::new());
}

/// A plan's connections reach the native transport: with seven, a file
/// with more than the least left is asked for in bounded ranges; with one,
/// in one open-ended request.
#[tokio::test]
async fn a_plans_connections_reach_the_native_transport() {
    // The least left for ranges is 32 MiB, so a file just past it.
    let body = body_of(33 << 20);
    let sha256 = sha256_of(&body);
    let pair = HubPair::start(body.clone(), Options::default()).await;
    let dir = tempfile::tempdir().expect("tempdir");
    let (mut seven, _) = plan(dir.path(), body.len() as u64, &sha256);
    seven.connections = 7;

    download_file(&seven, &pair.resolve_url())
        .await
        .expect("the file arrives");

    assert_eq!(std::fs::read(dir.path().join("model.gguf")).unwrap(), body);
    let ranges = pair.cdn_ranges();
    assert_eq!(ranges.len(), 5, "{ranges:?}");
    assert!(
        ranges
            .iter()
            .all(|range| range.as_deref().is_some_and(|range| !range.ends_with('-'))),
        "{ranges:?}"
    );

    let pair = HubPair::start(body.clone(), Options::default()).await;
    let dir = tempfile::tempdir().expect("tempdir");
    let (mut one, _) = plan(dir.path(), body.len() as u64, &sha256);
    one.connections = 1;

    download_file(&one, &pair.resolve_url())
        .await
        .expect("the file arrives");

    assert_eq!(std::fs::read(dir.path().join("model.gguf")).unwrap(), body);
    assert_eq!(pair.cdn_ranges(), [None]);
}

/// The paths a guard was asked about, in order.
type Asked = Arc<Mutex<Vec<PathBuf>>>;

/// A guard that, asked about `dest`, answers `refusals` in turn, `Some`
/// refusing with its words, and then allows; it allows any other path. It
/// keeps every path it is asked about.
fn guard(dest: &Path, refusals: Vec<Option<&'static str>>) -> (ReplaceGuard, Asked) {
    let asked = Asked::default();
    let kept = Arc::clone(&asked);
    let dest = dest.to_path_buf();
    let refusals = Arc::new(Mutex::new(refusals.into_iter()));
    let guard: ReplaceGuard = Arc::new(move |path: PathBuf| {
        kept.lock().unwrap().push(path.clone());
        let answer = if path == dest {
            refusals.lock().unwrap().next().flatten()
        } else {
            None
        };
        Box::pin(async move { answer.map_or(Ok(()), |why| Err(why.to_owned())) })
    });
    (guard, asked)
}

/// A guard that refuses every replacement, and keeps what it is asked.
fn refusing_all() -> (ReplaceGuard, Asked) {
    let asked = Asked::default();
    let kept = Arc::clone(&asked);
    let guard: ReplaceGuard = Arc::new(move |path: PathBuf| {
        kept.lock().unwrap().push(path);
        Box::pin(async { Err("refused".to_owned()) })
    });
    (guard, asked)
}

/// A file of other bytes a model being served uses is not fetched again:
/// the refusal comes before any request, in the guard's words, and the file
/// stays as it is.
#[tokio::test]
async fn a_replacement_the_guard_refuses_is_not_fetched() {
    let body = body_of(4096);
    let sha256 = sha256_of(&body);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: None,
    }])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("model.gguf");
    let old = other_bytes(4096);
    std::fs::write(&dest, &old).unwrap();
    let (mut plan, _) = plan(dir.path(), 4096, &sha256);
    let in_use = "model.gguf is used by model 'Zeta', which is being served on port 9000. Stop \
                  its server first.";
    let (refusing, asked) = guard(&dest, vec![Some(in_use)]);
    plan.replace_guard = Some(refusing);

    let refused = download_file(&plan, &server.url()).await;

    assert!(
        matches!(&refused, Err(e) if e.to_string() == in_use),
        "{refused:?}"
    );
    assert_eq!(server.request_count(), 0, "nothing is fetched");
    assert_eq!(*asked.lock().unwrap(), std::slice::from_ref(&dest));
    assert_eq!(std::fs::read(&dest).unwrap(), old);
}

/// A model started while the replacement was fetched refuses it at the
/// rename: the old file stays and the verified part with it, and the next
/// fetch, the model stopped, only renames it, asking nothing of the Hub.
#[tokio::test]
async fn a_replacement_refused_at_the_rename_keeps_its_verified_part() {
    let body = body_of(4096);
    let sha256 = sha256_of(&body);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: None,
    }])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("model.gguf");
    let old = other_bytes(4096);
    std::fs::write(&dest, &old).unwrap();
    let (mut plan, _) = plan(dir.path(), 4096, &sha256);
    let (refusing, asked) = guard(&dest, vec![None, Some("served now")]);
    plan.replace_guard = Some(refusing);

    let refused = download_file(&plan, &server.url()).await;

    assert!(
        matches!(&refused, Err(e) if e.to_string() == "served now"),
        "{refused:?}"
    );
    assert_eq!(
        *asked.lock().unwrap(),
        [dest.clone(), dest.clone()],
        "the destination, before the fetch and at the rename"
    );
    assert_eq!(std::fs::read(&dest).unwrap(), old, "the old file stays");
    let part = dir
        .path()
        .join(format!("model.gguf.{}.part", &sha256[..16]));
    assert_eq!(
        std::fs::read(&part).unwrap(),
        body,
        "the verified part stays"
    );
    assert_eq!(server.request_count(), 1);

    let landed = download_file(&plan, &server.url())
        .await
        .expect("the part is put in place");

    assert_eq!(landed, Landed::Fetched);
    assert_eq!(std::fs::read(&dest).unwrap(), body);
    assert_eq!(server.request_count(), 1, "nothing more is asked");
    assert_eq!(left(dir.path()), ["model.gguf"]);
}

/// With nothing at the destination there is nothing to replace: the file is
/// fetched and put in place, and the guard, which refuses everything, is
/// never asked.
#[tokio::test]
async fn a_new_file_is_fetched_without_asking_the_guard() {
    let body = body_of(4096);
    let sha256 = sha256_of(&body);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: None,
    }])
    .await;
    let dir = tempfile::tempdir().expect("tempdir");
    let (mut plan, _) = plan(dir.path(), 4096, &sha256);
    let (refusing, asked) = refusing_all();
    plan.replace_guard = Some(refusing);

    let landed = download_file(&plan, &server.url())
        .await
        .expect("the file is fetched");

    assert_eq!(landed, Landed::Fetched);
    assert_eq!(std::fs::read(dir.path().join("model.gguf")).unwrap(), body);
    assert!(asked.lock().unwrap().is_empty(), "the guard is never asked");
}

/// A file of the plan's bytes is kept as it is, and the guard, which
/// refuses everything, is never asked: nothing is replaced.
#[tokio::test]
async fn a_file_of_the_plans_bytes_is_adopted_without_asking_the_guard() {
    let body = body_of(4096);
    let sha256 = sha256_of(&body);
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("model.gguf"), &body).unwrap();
    let (mut plan, _) = plan(dir.path(), 4096, &sha256);
    let (refusing, asked) = refusing_all();
    plan.replace_guard = Some(refusing);

    let landed = download_file(&plan, NO_URL)
        .await
        .expect("the file is kept");

    assert_eq!(landed, Landed::Adopted);
    assert!(asked.lock().unwrap().is_empty(), "the guard is never asked");
}

/// A file kept for being the plan's bytes leaves no part of it behind: a
/// part under no SHA-256's name, and one under another's, both go.
#[tokio::test]
async fn an_adopted_file_leaves_no_part_behind() {
    let body = body_of(4096);
    let sha256 = sha256_of(&body);
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("model.gguf"), &body).unwrap();
    std::fs::write(dir.path().join("model.gguf.part"), &body[..100]).unwrap();
    let elsewhere = format!("model.gguf.{}.part", &sha256_of(&other_bytes(4096))[..16]);
    std::fs::write(dir.path().join(&elsewhere), b"other").unwrap();
    let (plan, _) = plan(dir.path(), 4096, &sha256);

    let landed = download_file(&plan, NO_URL)
        .await
        .expect("the file is kept");

    assert_eq!(landed, Landed::Adopted);
    assert_eq!(left(dir.path()), ["model.gguf"]);
}

/// A gated repository lists its files to anyone and refuses their bytes:
/// the transfer's 401 or 403 names the repository and the token it wants,
/// with no word of the network.
#[tokio::test]
async fn a_transfer_the_hub_refuses_wants_a_token() {
    for status in [401, 403] {
        let server = TestServer::start(vec![Reply::Status(status)]).await;
        let dir = tempfile::tempdir().expect("tempdir");
        let sha256 = sha256_of(&body_of(4096));
        let (plan, _) = plan(dir.path(), 4096, &sha256);

        let refused = download_file(&plan, &server.url()).await;

        assert_eq!(
            refused.map(|_| ()),
            Err(DownloadError::token_required("owner/repo")),
            "{status}"
        );
    }
}
