//! Tests for the native downloader, against a scripted loopback server.
//!
//! Hand-rolled on a raw [`TcpListener`] rather than reaching for `wiremock` or
//! `hyper`: `check_boundaries.sh` forbids `hyper` anywhere in `gglib-download`'s
//! dependency tree and `cargo tree --depth 1` sees dev-dependencies too, so a
//! ready-made harness would fail CI. Everything here is built from `tokio`,
//! which the crate already has, and `gglib-test-http`, which reads each
//! request over it and depends on nothing else.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gglib_test_http::Incoming;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use super::*;
use crate::executor::RawProgress;
use reqwest::header::ETAG;

// ============================================================================
// Test server
// ============================================================================

/// How the server should answer one request.
#[derive(Clone)]
pub(crate) enum Reply {
    /// Serve `body`, honouring `Range` and advertising `etag` when set.
    File { body: Vec<u8>, etag: Option<String> },
    /// Serve only the first `limit` bytes of `body`, then drop the connection
    /// mid-transfer without sending the rest. Simulates an interrupted download.
    Truncated { body: Vec<u8>, limit: usize },
    /// Answer with a bare status line.
    Status(u16),
    /// Ignore `Range` and always send the whole body with `200`.
    IgnoresRange { body: Vec<u8> },
    /// Answer with a 302 to `/cdn`, carrying `X-Linked-Etag` — this is how
    /// `HuggingFace`'s `resolve/` endpoint behaves, and the digest lives only
    /// on this hop.
    RedirectWithLinkedEtag { linked_etag: String },
    /// Serve `body` with a plain `ETag` that is 64 hex characters but is **not**
    /// the hash of the body — `HuggingFace`'s CDN does exactly this, echoing the
    /// Xet block hash from the URL path.
    CdnFile { body: Vec<u8>, decoy_etag: String },
    /// Advertise the full length, send the first `limit` bytes, then keep the
    /// connection open and never send the rest. The transfer stays mid-body
    /// until the client gives up on it.
    Stalls { body: Vec<u8>, limit: usize },
    /// Read the request, then keep the connection open and never answer. The
    /// client stays waiting for headers until it gives up.
    NeverAnswers,
    /// Honour `Range`, send the next `chunk` bytes from where it starts, then
    /// keep the connection open and send nothing more.
    StallsFrom { body: Vec<u8>, chunk: usize },
    /// Answer any request with a 206 of the whole body that says it starts
    /// at byte 0, whatever `Range` asked for.
    PartialFromStart { body: Vec<u8> },
    /// Answer a ranged request with a 206 of the rest of the body that does
    /// not say where it starts: no `Content-Range`.
    PartialWithoutRange { body: Vec<u8> },
    /// Honour `Range`, with the body's digest, and hang up when the answer
    /// is not read within `within`, as a server does with a connection
    /// nobody reads from.
    DropsIfUnread { body: Vec<u8>, within: Duration },
    /// Refuse the request for the rate limit, as Hugging Face did on
    /// 2026-11-23, its file allowance spent with `t` seconds to its reset.
    Limited { t: u64 },
    /// Serve, as [`Reply::File`] with its digest, the bytes held for the
    /// revision the request's `resolve/` address names
    /// ([`TestServer::resolve_url_at`]); a revision none is held for is not
    /// found.
    Revisions(Vec<(String, Vec<u8>)>),
}

pub(crate) struct TestServer {
    base_url: String,
    /// `Range` header value seen on each request, in order.
    ranges: Arc<Mutex<Vec<Option<String>>>>,
    requests: Arc<AtomicUsize>,
    handle: JoinHandle<()>,
}

impl TestServer {
    /// Bind an ephemeral loopback port. Replies are served in order; the last
    /// one repeats for any further requests.
    pub(crate) async fn start(script: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral loopback port");
        let base_url = format!(
            "http://{}",
            listener.local_addr().expect("resolve bound address")
        );

        let ranges = Arc::new(Mutex::new(Vec::new()));
        let requests = Arc::new(AtomicUsize::new(0));
        let handle = tokio::spawn(serve(
            listener,
            script,
            Arc::clone(&ranges),
            Arc::clone(&requests),
        ));

        Self {
            base_url,
            ranges,
            requests,
            handle,
        }
    }

    pub(crate) fn url(&self) -> String {
        format!("{}/model.gguf", self.base_url)
    }

    /// The file's address as the Hub gives it, under `resolve/`: one that
    /// counts against the file allowance.
    pub(crate) fn resolve_url(&self) -> String {
        self.resolve_url_at("main")
    }

    /// `http://127.0.0.1:<port>`: the root a Hub's addresses are under.
    pub(crate) fn root(&self) -> &str {
        &self.base_url
    }

    /// The file's address as the Hub gives it at `revision`.
    pub(crate) fn resolve_url_at(&self, revision: &str) -> String {
        format!("{}/owner/repo/resolve/{revision}/model.gguf", self.base_url)
    }

    /// The count of requests the server has had, for a sink that reads it
    /// as it is told something.
    pub(crate) fn counter(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.requests)
    }

    pub(crate) fn ranges(&self) -> Vec<Option<String>> {
        self.ranges.lock().unwrap().clone()
    }

    pub(crate) fn request_count(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn serve(
    listener: TcpListener,
    script: Vec<Reply>,
    ranges: Arc<Mutex<Vec<Option<String>>>>,
    requests: Arc<AtomicUsize>,
) {
    loop {
        let Ok(incoming) = gglib_test_http::incoming(&listener).await else {
            return;
        };
        let n = requests.fetch_add(1, Ordering::SeqCst);
        let reply = script
            .get(n)
            .or_else(|| script.last())
            .cloned()
            .unwrap_or(Reply::Status(500));

        let ranges = Arc::clone(&ranges);
        tokio::spawn(async move {
            let _ = handle_one(incoming, reply, ranges).await;
        });
    }
}

async fn handle_one(
    incoming: Incoming,
    reply: Reply,
    ranges: Arc<Mutex<Vec<Option<String>>>>,
) -> std::io::Result<()> {
    let (request, mut socket) = incoming.request().await?;
    let range = request.header("range").map(str::to_owned);
    ranges.lock().unwrap().push(range.clone());

    let start: usize = range
        .as_deref()
        .and_then(|r| r.strip_prefix("bytes="))
        .and_then(|r| r.split('-').next())
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);

    let socket = &mut socket;

    match reply {
        Reply::Status(code) => {
            let head =
                format!("HTTP/1.1 {code} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            socket.write_all(head.as_bytes()).await?;
        }
        Reply::IgnoresRange { body } => {
            write_full(socket, &body, None).await?;
        }
        Reply::RedirectWithLinkedEtag { linked_etag } => {
            let head = format!(
                "HTTP/1.1 302 Found\r\nLocation: /cdn\r\nContent-Length: 0\r\nX-Linked-Etag: \"{linked_etag}\"\r\nConnection: close\r\n\r\n"
            );
            socket.write_all(head.as_bytes()).await?;
        }
        Reply::CdnFile { body, decoy_etag } => {
            if start > 0 {
                let slice = &body[start..];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nETag: \"{decoy_etag}\"\r\nConnection: close\r\n\r\n",
                    slice.len(),
                    start,
                    body.len() - 1,
                    body.len()
                );
                socket.write_all(head.as_bytes()).await?;
                socket.write_all(slice).await?;
            } else {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"{decoy_etag}\"\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(head.as_bytes()).await?;
                socket.write_all(&body).await?;
            }
        }
        Reply::File { body, etag } => file(socket, &body, etag.as_deref(), start).await?,
        Reply::Revisions(held) => {
            let asked = request
                .path
                .strip_prefix("/owner/repo/resolve/")
                .and_then(|rest| rest.split_once('/'))
                .map(|(revision, _)| revision);
            let found = held
                .iter()
                .find(|(revision, _)| Some(revision.as_str()) == asked);
            if let Some((_, body)) = found {
                file(socket, body, Some(&sha256_of(body)), start).await?;
            } else {
                let refusal =
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                socket.write_all(refusal.as_bytes()).await?;
            }
        }
        Reply::Truncated { body, limit } => {
            // Advertise the full length, then send less and hang up. The client
            // must treat what it got as a resumable partial.
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            socket.write_all(head.as_bytes()).await?;
            socket.write_all(&body[..limit]).await?;
        }
        Reply::Stalls { body, limit } => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            socket.write_all(head.as_bytes()).await?;
            socket.write_all(&body[..limit]).await?;
            socket.flush().await?;
            // Held open until the test's runtime goes away with the task.
            std::future::pending::<()>().await;
        }
        Reply::NeverAnswers => {
            std::future::pending::<()>().await;
        }
        Reply::StallsFrom { body, chunk } => stall_from(socket, &body, start, chunk).await?,
        Reply::Limited { t } => socket.write_all(limited(t).as_bytes()).await?,
        reply @ (Reply::PartialFromStart { .. }
        | Reply::PartialWithoutRange { .. }
        | Reply::DropsIfUnread { .. }) => partial(socket, reply, start).await?,
    }

    socket.flush().await?;
    Ok(())
}

/// `body` from byte `start`, with `etag` as its digest: the whole of it, the
/// rest of it from `start`, or, from past its end, a `416`.
async fn file(
    socket: &mut tokio::net::TcpStream,
    body: &[u8],
    etag: Option<&str>,
    start: usize,
) -> std::io::Result<()> {
    if start >= body.len() {
        let head = format!(
            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\n{}Connection: close\r\n\r\n",
            etag_header(etag)
        );
        socket.write_all(head.as_bytes()).await
    } else if start > 0 {
        let slice = &body[start..];
        let head = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\n{}Connection: close\r\n\r\n",
            slice.len(),
            start,
            body.len() - 1,
            body.len(),
            etag_header(etag)
        );
        socket.write_all(head.as_bytes()).await?;
        socket.write_all(slice).await
    } else {
        write_full(socket, body, etag).await
    }
}

/// The refusal Hugging Face answered a spent allowance with, on 2026-11-23,
/// for the file allowance with `t` seconds to its reset. The address in its
/// sentence is a documentation one.
fn limited(t: u64) -> String {
    let said = "We had to rate limit your IP (203.0.113.7). To continue using our service, \
                create a HF account or login to your existing account, and make sure you pass \
                a HF_TOKEN if you're using the API.";
    let body = format!("{{\"error\":\"{said}\",\"retryAfter\":{t}}}");
    format!(
        "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json; charset=utf-8\r\n\
         Content-Length: {}\r\nRateLimit: \"resolvers\";r=0;t={t}\r\n\
         RateLimit-Policy: \"fixed window\";\"resolvers\";q=3000;w=300\r\n\
         Retry-After: {t}\r\nX-Error-Message: {said}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// The 206 answers that cannot be placed, or are not read in time.
async fn partial(
    socket: &mut tokio::net::TcpStream,
    reply: Reply,
    start: usize,
) -> std::io::Result<()> {
    match reply {
        Reply::PartialFromStart { body } => {
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes 0-{}/{}\r\nConnection: close\r\n\r\n",
                body.len(),
                body.len() - 1,
                body.len()
            );
            socket.write_all(head.as_bytes()).await?;
            socket.write_all(&body).await?;
        }
        Reply::PartialWithoutRange { body } => {
            let slice = &body[start..];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                slice.len()
            );
            socket.write_all(head.as_bytes()).await?;
            socket.write_all(slice).await?;
        }
        Reply::DropsIfUnread { body, within } => {
            let slice = &body[start..];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\n{}Connection: close\r\n\r\n",
                slice.len(),
                start,
                body.len() - 1,
                body.len(),
                etag_header(Some(&sha256_of(&body)))
            );
            let answer = async {
                socket.write_all(head.as_bytes()).await?;
                socket.write_all(slice).await?;
                socket.flush().await
            };
            // Unread in time: hang up with the rest unsent.
            if tokio::time::timeout(within, answer).await.is_err() {
                return Ok(());
            }
        }
        _ => unreachable!("only the partial answers come here"),
    }
    socket.flush().await
}

/// Honour a `Range` from `start`, send `chunk` bytes from there, then hold
/// the connection open and send nothing more.
async fn stall_from(
    socket: &mut tokio::net::TcpStream,
    body: &[u8],
    start: usize,
    chunk: usize,
) -> std::io::Result<()> {
    let end = (start + chunk).min(body.len());
    let head = if start > 0 {
        format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
            body.len() - start,
            start,
            body.len() - 1,
            body.len()
        )
    } else {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
    };
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(&body[start..end]).await?;
    socket.flush().await?;
    std::future::pending::<()>().await;
    Ok(())
}

async fn write_full(
    socket: &mut tokio::net::TcpStream,
    body: &[u8],
    etag: Option<&str>,
) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n",
        body.len(),
        etag_header(etag)
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body).await
}

fn etag_header(etag: Option<&str>) -> String {
    etag.map_or_else(String::new, |e| format!("X-Linked-Etag: \"{e}\"\r\n"))
}

// ============================================================================
// Fixtures
// ============================================================================

pub(crate) fn body_of(len: usize) -> Vec<u8> {
    // A repeating non-power-of-two pattern, so a mis-sliced resume shows up as a
    // content mismatch rather than lining up by accident.
    (0..len)
        .map(|i| u8::try_from(i % 251).unwrap_or_default())
        .collect()
}

/// Every `(downloaded, total)` pair the downloader reported, in order.
type ProgressLog = Arc<Mutex<Vec<(u64, u64)>>>;

fn len_of(body: &[u8]) -> u64 {
    body.len() as u64
}

pub(crate) fn sha256_of(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Collects every `(written, total)` the downloader reports.
fn recording_progress() -> (RawCallback, ProgressLog) {
    let seen = ProgressLog::default();
    let sink = Arc::clone(&seen);
    let cb = move |p: RawProgress| sink.lock().unwrap().push((p.written, p.total.unwrap_or(0)));
    (Arc::new(cb), seen)
}

pub(in crate::executor) struct Fixture {
    _dir: tempfile::TempDir,
    pub(in crate::executor) dest: PathBuf,
}

impl Fixture {
    pub(in crate::executor) fn new() -> Self {
        let dir = tempfile::tempdir().expect("create temp dir");
        let dest = dir.path().join("model.gguf");
        Self { _dir: dir, dest }
    }

    /// The part of a download whose SHA-256 is none: one no test that
    /// completes uses.
    pub(in crate::executor) fn part(&self) -> PathBuf {
        part_path_for(&self.dest, "")
    }

    /// The part a download of `body` keeps its bytes in.
    pub(in crate::executor) fn part_of(&self, body: &[u8]) -> PathBuf {
        part_path_for(&self.dest, &sha256_of(body))
    }
}

impl NativeDownload<'_> {
    /// This download, checked against the SHA-256 of `body`: the file a
    /// test serves.
    pub(crate) fn of(self, body: &[u8]) -> Self {
        self.checked(&sha256_of(body))
    }

    /// This download, checked against `sha256`.
    pub(crate) fn checked(self, sha256: &str) -> Self {
        Self {
            sha256: sha256.to_owned(),
            ..self
        }
    }
}

pub(crate) fn request<'a>(
    url: &'a str,
    dest: &'a Path,
    expected_size: Option<u64>,
    progress: Option<RawCallback>,
) -> NativeDownload<'a> {
    NativeDownload {
        url,
        dest,
        sha256: String::new(),
        replace_guard: None,
        token: None,
        expected_size,
        progress,
        cancel: None,
        notice: None,
        stall_after: STALL_AFTER,
        ranges: RangePlan::one_connection(),
    }
}

// ============================================================================
// Happy path and atomicity
// ============================================================================

/// The stand-in answers each revision with its own bytes: a commit's are
/// fetched though `main` holds others, and a revision it does not hold is
/// not found.
#[tokio::test]
async fn a_revision_is_answered_with_its_own_bytes() {
    let (at_commit, at_main) = (body_of(3000), body_of(3100));
    let commit = "89abcdef0123456789abcdef0123456789abcdef";
    let server = TestServer::start(vec![Reply::Revisions(vec![
        (commit.to_owned(), at_commit.clone()),
        ("main".to_owned(), at_main),
    ])])
    .await;
    let fx = Fixture::new();

    let url = server.resolve_url_at(commit);
    download_file(
        &build_client(),
        &request(&url, &fx.dest, None, None).of(&at_commit),
    )
    .await
    .expect("the commit's file downloads");
    assert_eq!(std::fs::read(&fx.dest).unwrap(), at_commit);

    let elsewhere = server.resolve_url_at("v1.0");
    let refused = download_file(
        &build_client(),
        &request(&elsewhere, &Fixture::new().dest, None, None),
    )
    .await;
    assert!(
        matches!(refused, Err(NativeError::NotFound(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn downloads_a_file_and_publishes_it_atomically() {
    let body = body_of(4096);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: Some(sha256_of(&body)),
    }])
    .await;
    let fx = Fixture::new();
    let (progress, seen) = recording_progress();

    let url = server.url();
    download_file(
        &build_client(),
        &request(&url, &fx.dest, Some(len_of(&body)), Some(progress)).of(&body),
    )
    .await
    .expect("download succeeds");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), body);
    assert!(
        !fx.part().exists(),
        "the .part file must be gone once the file is published"
    );

    let (last_downloaded, last_total) = {
        let seen = seen.lock().unwrap();
        *seen.last().expect("at least one progress report")
    };
    assert_eq!(last_downloaded, len_of(&body));
    assert_eq!(last_total, len_of(&body));
}

#[tokio::test]
async fn a_file_with_no_usable_etag_is_still_verified_by_size() {
    let body = body_of(2048);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        // Opaque etag: not a digest, so it must be ignored rather than compared.
        etag: Some("686897696a7c876b7e".to_string()),
    }])
    .await;
    let fx = Fixture::new();

    let url = server.url();
    let err = download_file(
        &build_client(),
        &request(&url, &fx.dest, Some(9999), None).of(&body),
    )
    .await
    .expect_err("a wrong expected size must fail");

    assert!(
        matches!(err, NativeError::SizeMismatch { .. }),
        "got {err:?}"
    );
    assert!(!fx.dest.exists());
}

// ============================================================================
// Progress throttling
// ============================================================================

#[tokio::test]
async fn progress_reports_are_throttled_but_land_on_the_final_count() {
    // 4 MB arrives as hundreds of network chunks; per-chunk reporting would
    // log hundreds of samples. A loopback transfer completes in well under a
    // second, so the 100ms throttle admits only a handful.
    let body = body_of(4 << 20);
    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: Some(sha256_of(&body)),
    }])
    .await;
    let fx = Fixture::new();
    let (progress, seen) = recording_progress();

    let url = server.url();
    download_file(
        &build_client(),
        &request(&url, &fx.dest, Some(len_of(&body)), Some(progress)).of(&body),
    )
    .await
    .expect("download succeeds");

    let (count, last) = {
        let seen = seen.lock().unwrap();
        (seen.len(), *seen.last().expect("at least one report"))
    };
    assert!(
        count < 30,
        "throttle should shed nearly all per-chunk reports, got {count}"
    );
    assert_eq!(
        last,
        (len_of(&body), len_of(&body)),
        "the final report must land on the exact final byte count"
    );
}

// ============================================================================
// Resume after interrupt
// ============================================================================

#[tokio::test]
async fn resumes_after_an_interrupted_transfer() {
    let body = body_of(8192);
    let cut = 3000;
    let etag = sha256_of(&body);

    let server = TestServer::start(vec![
        Reply::Truncated {
            body: body.clone(),
            limit: cut,
        },
        // The reconnect after the cut is refused, which ends the first
        // attempt: a refusal is an answer, not a lost connection.
        Reply::Status(503),
        Reply::File {
            body: body.clone(),
            etag: Some(etag),
        },
    ])
    .await;
    let fx = Fixture::new();
    let url = server.url();
    let size = Some(len_of(&body));

    // First attempt: the server hangs up mid-body, then refuses.
    let err = download_file(
        &build_client(),
        &request(&url, &fx.dest, size, None).of(&body),
    )
    .await
    .expect_err("a truncated body must not be accepted");
    assert!(
        matches!(err, NativeError::Http { status: 503, .. }),
        "got {err:?}"
    );

    // The bytes that did arrive are kept for the retry.
    let partial = std::fs::metadata(fx.part_of(&body))
        .expect("a .part file survives the interruption")
        .len();
    let sent = len_of(&body[..cut]);
    assert!(
        partial > 0 && partial <= sent,
        "kept {partial} of the {sent} bytes that arrived"
    );
    assert!(!fx.dest.exists(), "nothing is published yet");

    // Second attempt: resumes rather than restarting.
    let (progress, seen) = recording_progress();
    download_file(
        &build_client(),
        &request(&url, &fx.dest, size, Some(progress)).of(&body),
    )
    .await
    .expect("the retry completes");

    assert_eq!(
        std::fs::read(&fx.dest).unwrap(),
        body,
        "the resumed file must be byte-exact — proving the hasher was seeded \
         with the bytes already on disk, since the etag check passed"
    );
    assert!(!fx.part_of(&body).exists());

    let ranges = server.ranges();
    assert_eq!(ranges.len(), 3, "three requests: {ranges:?}");
    assert_eq!(ranges[0], None, "the first attempt asks for the whole file");
    assert_eq!(
        ranges[2],
        Some(format!("bytes={partial}-")),
        "the retry asks only for what is missing"
    );

    let reports = seen.lock().unwrap().clone();
    assert_eq!(
        reports.first().map(|(d, _)| *d),
        Some(partial),
        "progress resumes from the bytes already on disk, it does not restart at 0"
    );
    assert!(
        reports.windows(2).all(|w| w[1].0 >= w[0].0),
        "progress must never go backwards: {reports:?}"
    );
}

#[tokio::test]
async fn restarts_when_the_server_ignores_the_range_request() {
    let body = body_of(5000);
    let fx = Fixture::new();

    // Leave a stale partial behind, under the file's own name, that does
    // NOT match the real file.
    std::fs::write(fx.part_of(&body), vec![0xff_u8; 1000]).unwrap();

    let server = TestServer::start(vec![Reply::IgnoresRange { body: body.clone() }]).await;
    let url = server.url();

    download_file(
        &build_client(),
        &request(&url, &fx.dest, Some(len_of(&body)), None).of(&body),
    )
    .await
    .expect("download succeeds");

    assert_eq!(
        std::fs::read(&fx.dest).unwrap(),
        body,
        "a 200 answer to a ranged request means the stale partial must be discarded"
    );
}

/// A part already as long as the file, which hashes to its SHA-256, is put
/// in place with nothing asked of the server.
#[tokio::test]
async fn a_complete_partial_file_is_published_without_refetching() {
    let body = body_of(2048);
    let fx = Fixture::new();
    std::fs::write(fx.part_of(&body), &body).unwrap();

    let server = TestServer::start(vec![Reply::File {
        body: body.clone(),
        etag: Some(sha256_of(&body)),
    }])
    .await;
    let url = server.url();

    download_file(
        &build_client(),
        &request(&url, &fx.dest, Some(len_of(&body)), None).of(&body),
    )
    .await
    .expect("the part is the whole file");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), body);
    assert!(!fx.part_of(&body).exists());
    assert_eq!(server.request_count(), 0, "nothing is asked");
}

// ============================================================================
// Redirects — the HuggingFace shape
// ============================================================================

/// The exact production shape: `resolve/` 302s with `X-Linked-Etag` (the real
/// SHA-256), and the CDN it points at serves the bytes with a plain `ETag` that
/// is the Xet *block* hash — 64 hex characters, so indistinguishable from a
/// content digest by shape, but a completely different value.
///
/// Letting reqwest follow the redirect and reading the etag off the final
/// response made every real download fail with a bogus integrity error. Nothing
/// in the suite caught it, because no test served a redirect.
#[tokio::test]
async fn the_digest_comes_from_the_redirect_not_the_cdn() {
    let body = body_of(4096);
    let real_sha = sha256_of(&body);
    // 64 hex chars, but the hash of something else entirely.
    let xet_block_hash = sha256_of(b"a xet block, not this file");
    assert_ne!(real_sha, xet_block_hash);

    let server = TestServer::start(vec![
        Reply::RedirectWithLinkedEtag {
            linked_etag: real_sha,
        },
        Reply::CdnFile {
            body: body.clone(),
            decoy_etag: xet_block_hash,
        },
    ])
    .await;
    let fx = Fixture::new();

    let url = server.url();
    download_file(
        &build_client(),
        &request(&url, &fx.dest, Some(len_of(&body)), None).of(&body),
    )
    .await
    .expect("the CDN's decoy etag must not be mistaken for a content digest");

    assert_eq!(std::fs::read(&fx.dest).unwrap(), body);
    assert_eq!(server.request_count(), 2, "one redirect hop, then the CDN");
}

/// An `X-Linked-Etag` on the redirect that is not the download's own SHA-256
/// refuses the transfer at the redirect: the CDN is never asked.
#[tokio::test]
async fn a_bad_linked_etag_is_refused_at_the_redirect() {
    let body = body_of(4096);
    let wrong = sha256_of(b"not this file either");

    let server = TestServer::start(vec![
        Reply::RedirectWithLinkedEtag {
            linked_etag: wrong.clone(),
        },
        Reply::CdnFile {
            body: body.clone(),
            decoy_etag: "0".repeat(64),
        },
    ])
    .await;
    let fx = Fixture::new();

    let url = server.url();
    let err = download_file(
        &build_client(),
        &request(&url, &fx.dest, None, None).of(&body),
    )
    .await
    .expect_err("a wrong X-Linked-Etag must be refused");

    assert!(
        matches!(&err, NativeError::OtherBytes { given, .. } if *given == wrong),
        "got {err:?}"
    );
    assert_eq!(server.request_count(), 1, "the redirect alone");
    assert!(!fx.dest.exists());
}

/// A bearer token authenticates us to `HuggingFace`; the CDN URL it redirects to
/// is pre-signed. Forwarding the token across hosts would leak it.
#[tokio::test]
async fn a_redirect_chain_terminates_rather_than_looping() {
    let server = TestServer::start(vec![Reply::RedirectWithLinkedEtag {
        linked_etag: "a".repeat(64),
    }])
    .await;
    let fx = Fixture::new();

    let url = server.url();
    let err = download_file(
        &build_client(),
        &request(&url, &fx.dest, None, None).checked(&"a".repeat(64)),
    )
    .await
    .expect_err("an endless redirect chain must not hang");

    assert!(
        matches!(err, NativeError::TooManyRedirects(_)),
        "got {err:?}"
    );
    assert!(!fx.dest.exists());
}

// ============================================================================
// Checksum mismatch
// ============================================================================

#[tokio::test]
async fn a_checksum_mismatch_fails_and_clears_the_partial_file() {
    let body = body_of(4096);
    let server = TestServer::start(vec![Reply::File { body, etag: None }]).await;
    let fx = Fixture::new();
    // The SHA-256 the download was resolved with: of other bytes.
    let listed = sha256_of(b"something else");

    let url = server.url();
    let err = download_file(
        &build_client(),
        &request(&url, &fx.dest, None, None).checked(&listed),
    )
    .await
    .expect_err("bytes that do not match the download's digest must be rejected");

    match err {
        NativeError::ChecksumMismatch { expected, actual } => {
            assert_eq!(expected, listed);
            assert_ne!(expected, actual);
        }
        other => panic!("expected ChecksumMismatch, got {other:?}"),
    }

    assert!(!fx.dest.exists(), "corrupt bytes must never be published");
    assert!(
        !part_path_for(&fx.dest, &listed).exists(),
        "the .part file must be cleared so a retry starts clean rather than \
         resuming onto known-bad bytes forever"
    );
}

// ============================================================================
// Network failure
// ============================================================================

#[tokio::test]
async fn a_404_is_reported_as_not_found() {
    let server = TestServer::start(vec![Reply::Status(404)]).await;
    let fx = Fixture::new();

    let url = server.url();
    let err = download_file(&build_client(), &request(&url, &fx.dest, None, None))
        .await
        .expect_err("404 must fail");

    assert!(matches!(err, NativeError::NotFound(_)), "got {err:?}");
    assert!(!fx.dest.exists());
    assert!(!fx.part().exists(), "nothing should be created for a 404");
}

#[tokio::test]
async fn a_server_error_preserves_its_status_code() {
    let server = TestServer::start(vec![Reply::Status(503)]).await;
    let fx = Fixture::new();

    let url = server.url();
    let err = download_file(&build_client(), &request(&url, &fx.dest, None, None))
        .await
        .expect_err("503 must fail");

    match err {
        NativeError::Http { status, .. } => assert_eq!(status, 503),
        other => panic!("expected Http, got {other:?}"),
    }
    assert!(!fx.dest.exists());
}

#[tokio::test]
async fn an_unreachable_host_is_a_network_error() {
    // Bind and immediately drop, so the port is almost certainly refused.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);

    let fx = Fixture::new();
    let url = format!("http://{addr}/model.gguf");
    let err = download_file(&build_client(), &request(&url, &fx.dest, None, None))
        .await
        .expect_err("a refused connection must fail");

    assert!(matches!(err, NativeError::Network(_)), "got {err:?}");
    assert!(!fx.dest.exists());
}

/// A download cancelled before it starts asks the server nothing.
#[tokio::test]
async fn a_download_cancelled_before_it_starts_asks_the_server_nothing() {
    let body = body_of(8192);
    let server = TestServer::start(vec![Reply::Truncated { body, limit: 2000 }]).await;
    let fx = Fixture::new();

    let cancel = CancellationToken::new();
    cancel.cancel();

    let url = server.url();
    let err = download_file(
        &build_client(),
        &NativeDownload {
            url: &url,
            dest: &fx.dest,
            sha256: String::new(),
            replace_guard: None,
            token: None,
            expected_size: None,
            progress: None,
            cancel: Some(cancel),
            notice: None,
            stall_after: STALL_AFTER,
            ranges: RangePlan::one_connection(),
        },
    )
    .await
    .expect_err("a cancelled download must not report success");

    assert!(matches!(err, NativeError::Cancelled), "got {err:?}");
    assert!(!fx.dest.exists());
    assert!(!fx.part().exists());
    assert_eq!(server.request_count(), 0);
}

/// A cancel while the server has not answered yet ends the transfer at
/// once: it does not wait for headers that may never come.
#[tokio::test]
async fn a_cancel_while_the_server_is_silent_ends_the_transfer_at_once() {
    let server = TestServer::start(vec![Reply::NeverAnswers]).await;
    let fx = Fixture::new();
    let cancel = CancellationToken::new();

    let url = server.url();
    let client = build_client();
    let request = NativeDownload {
        url: &url,
        dest: &fx.dest,
        sha256: String::new(),
        replace_guard: None,
        token: None,
        expected_size: None,
        progress: None,
        cancel: Some(cancel.clone()),
        notice: None,
        stall_after: STALL_AFTER,
        ranges: RangePlan::one_connection(),
    };
    let transfer = download_file(&client, &request);
    let cancelled_shortly = async {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        cancel.cancel();
    };
    let (err, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(transfer, cancelled_shortly)
    })
    .await
    .expect("the transfer ends once cancelled, not when the server does");

    assert!(matches!(err, Err(NativeError::Cancelled)), "got {err:?}");
    assert!(!fx.part().exists(), "nothing arrived to keep");
    assert_eq!(server.request_count(), 1);
}

// ============================================================================
// Header parsing
// ============================================================================

#[test]
fn the_linked_etag_wins_over_a_decoy_etag_on_the_same_response() {
    let digest = "a".repeat(64);
    let other = "b".repeat(64);
    let mut headers = HeaderMap::new();
    headers.insert(ETAG, format!("\"{other}\"").parse().unwrap());
    headers.insert(X_LINKED_ETAG, format!("\"{digest}\"").parse().unwrap());

    assert_eq!(expected_digest(&headers), Some(digest));
}

/// A plain `ETag` is never a digest source, however well-formed it looks.
/// `HuggingFace`'s CDN puts the Xet block hash there — 64 hex characters, and
/// not the hash of the file. Trusting it failed every real download.
#[test]
fn a_plain_etag_is_never_trusted_as_a_digest() {
    let looks_like_a_digest = "c".repeat(64);
    for value in [
        format!("\"{looks_like_a_digest}\""),
        format!("W/\"{looks_like_a_digest}\""),
    ] {
        let mut headers = HeaderMap::new();
        headers.insert(ETAG, value.parse().unwrap());
        assert_eq!(
            expected_digest(&headers),
            None,
            "ETag {value} must not be used as a content digest"
        );
    }
}

#[test]
fn a_weak_validator_on_the_linked_etag_is_unwrapped() {
    let digest = "c".repeat(64);
    let mut headers = HeaderMap::new();
    headers.insert(X_LINKED_ETAG, format!("W/\"{digest}\"").parse().unwrap());

    assert_eq!(expected_digest(&headers), Some(digest));
}

#[test]
fn a_malformed_linked_etag_is_not_treated_as_a_checksum() {
    for value in [
        "\"686897696a7c876b7e\"",
        "\"not-a-hash\"",
        "\"\"",
        "W/\"xyz\"",
    ] {
        let mut headers = HeaderMap::new();
        headers.insert(X_LINKED_ETAG, value.parse().unwrap());
        assert_eq!(expected_digest(&headers), None, "for x-linked-etag {value}");
    }
}

#[test]
fn an_absent_etag_yields_no_digest() {
    assert_eq!(expected_digest(&HeaderMap::new()), None);
}

#[test]
fn content_range_supplies_the_authoritative_total() {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_RANGE, "bytes 100-199/500".parse().unwrap());
    headers.insert(reqwest::header::CONTENT_LENGTH, "100".parse().unwrap());

    assert_eq!(total_size(&headers, 100), Some(500));
}

#[test]
fn content_length_plus_the_resume_offset_is_the_fallback_total() {
    let mut headers = HeaderMap::new();
    headers.insert(reqwest::header::CONTENT_LENGTH, "400".parse().unwrap());

    assert_eq!(total_size(&headers, 100), Some(500));
}

#[test]
fn an_unknown_content_range_total_is_not_invented() {
    assert_eq!(parse_content_range_total("bytes 0-99/*"), None);
    assert_eq!(parse_content_range_total("bytes 0-99/500"), Some(500));
}

/// A part is named for the first 16 hex digits of the file's SHA-256, so
/// two files of other bytes never share one.
#[test]
fn part_paths_sit_beside_their_destination_named_for_their_bytes() {
    let dest = Path::new("/models/repo/model.gguf");
    let sha256 = "ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
    assert_eq!(
        part_path_for(dest, sha256),
        PathBuf::from("/models/repo/model.gguf.abcdef0123456789.part")
    );
    assert_eq!(
        part_path_for(dest, ""),
        PathBuf::from("/models/repo/model.gguf.part")
    );
}
