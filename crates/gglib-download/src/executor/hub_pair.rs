//! A stand-in Hugging Face Hub and the CDN it sends a large file's bytes
//! from, on two loopback ports, so the two are different origins.
//!
//! The Hub answers `resolve/` for one file, `model.gguf`, at two
//! revisions, [`COMMIT`] and `main`, as the real one did on 2026-12-10: a
//! `302` to a freshly signed CDN address, with the file's digest and size
//! in `X-Linked-Etag` and `X-Linked-Size`. In small-file mode it answers a
//! `307` to a path on itself instead, with a 40-hex etag that is not a
//! SHA-256, and serves that path itself. `main` holds the commit's bytes
//! unless [`Options::main`] gives it others, as a repository that gained a
//! commit since does; any other revision is not found.
//!
//! The CDN's path and `ETag` carry a stand-in Xet hash: 64 hex characters
//! that are not the file's SHA-256, so a client that takes its digest from
//! either fails here as it would against the real one. The CDN answers by
//! what is asked, never by arrival order: a `Range` gets
//! exactly its bytes, and a fault [`Rule`] picks its request by the first
//! byte asked for. Each server records every request it is sent, in arrival
//! order (see [`Seen`]).
//!
//! Both are built from `tokio` and `gglib-test-http`, as `TestServer` is,
//! and every connection's request is read whole before it is answered.
//! `gglib_test_http::Incoming::request` takes the connection and hands back
//! a bare stream, with no way to read a second request from it, so every
//! answer says `Connection: close` and a client opens one connection per
//! request (see [`head`]).

use std::fmt::Write as _;
use std::io;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gglib_test_http::Request;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

#[path = "hub_pair_faults.rs"]
mod faults;

use faults::send_file;
pub(crate) use faults::{Fault, Rule};

/// The file's name in the repository.
const NAME: &str = "model.gguf";
/// The commit the pair holds the file at.
pub(crate) const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
/// Where small-file mode's `307` points, on the Hub, before the etag.
const CACHE: &str = "/api/resolve-cache/models/owner/repo/";

/// How the pair behaves. `Default` is a large file, served without faults.
#[derive(Clone, Default)]
pub(crate) struct Options {
    /// Answer `resolve/` with a `307` to a path on the Hub, which serves the
    /// file itself, as the Hub does for a file not kept in Xet.
    pub(crate) small_file: bool,
    /// A `RateLimit` header value put on every Hub answer, such as
    /// `"resolvers";r=2999;t=300`.
    pub(crate) rate_limit: Option<String>,
    /// Refuse the lookups whose index (counted from 0) is in the range this
    /// way: `0..2` the first two, `1..2` only the second, `0..usize::MAX`
    /// every one.
    pub(crate) refuse: Option<(Range<usize>, Refusal)>,
    /// From lookup `n` on (counted from 0, refused ones included), the file
    /// is these bytes: a new digest and size, at a new CDN path.
    pub(crate) change: Option<(usize, Vec<u8>)>,
    /// From lookup `n` on, the `302`'s `X-Linked-Size` states this size,
    /// the file's bytes and digest unchanged: the Hub's word on the size
    /// moved while its CDN's did not.
    pub(crate) linked_size: Option<(usize, u64)>,
    /// The CDN's faults. For each request the first rule that matches and
    /// has turns left is applied.
    pub(crate) faults: Vec<Rule>,
    /// The bytes `main` holds, when they are not [`COMMIT`]'s: the
    /// repository gained a commit that changed the file.
    pub(crate) main: Option<Vec<u8>>,
}

/// How the Hub refuses a lookup.
#[derive(Clone, Copy)]
pub(crate) enum Refusal {
    /// `429` in the form Hugging Face used on 2026-11-23, `t` seconds to the
    /// allowance's reset.
    Limited { t: u64 },
    /// A bare status with a short text body: 401 or 403 for a gated repo.
    Status(u16),
}

/// One request as a server received it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seen {
    /// The request target as sent, query included.
    pub(crate) path: String,
    /// The `Range` header, as sent.
    pub(crate) range: Option<String>,
    /// Whether an `Authorization` header came.
    pub(crate) authorization: bool,
}

struct File {
    body: Vec<u8>,
    sha256: String,
    /// 64 hex characters standing in for the Xet hash the real CDN puts in
    /// its path and its `ETag`: shaped like a SHA-256, and not the body's.
    xet: String,
    /// 40 hex characters standing in for a git blob id: not the body's
    /// SHA-256, nor a prefix of it.
    blob: String,
}

impl File {
    fn new(body: Vec<u8>) -> Self {
        let sha256 = hex(&Sha256::digest(&body));
        let xet = hex(&Sha256::new()
            .chain_update(b"xet")
            .chain_update(&body)
            .finalize());
        let blob = hex(&Sha256::new()
            .chain_update(b"blob ")
            .chain_update(&body)
            .finalize())[..40]
            .to_owned();
        Self {
            body,
            sha256,
            xet,
            blob,
        }
    }
}

impl Shared {
    /// Lapse every signature given so far.
    fn lapse(&self) {
        let signed = self.signed.load(Ordering::SeqCst);
        self.lapsed_below.store(signed, Ordering::SeqCst);
    }
}

struct Shared {
    /// The file, then the file it changes to, then the file `main` holds
    /// when it is another.
    files: Vec<File>,
    options: Options,
    rules: Mutex<Vec<Rule>>,
    hub_seen: Mutex<Vec<Seen>>,
    cdn_seen: Mutex<Vec<Seen>>,
    lookups: AtomicUsize,
    /// The signatures given so far are `0..signed`.
    signed: AtomicUsize,
    /// Signatures below this have lapsed.
    lapsed_below: AtomicUsize,
    cdn_origin: String,
}

/// The two servers. Dropping the pair stops both and closes every
/// connection they hold.
pub(crate) struct HubPair {
    hub_origin: String,
    shared: Arc<Shared>,
    tasks: [JoinHandle<()>; 2],
}

impl HubPair {
    /// Start the Hub and the CDN for a file of these bytes.
    pub(crate) async fn start(body: Vec<u8>, options: Options) -> Self {
        let (hub, hub_origin) = bind().await;
        let (cdn, cdn_origin) = bind().await;
        let mut files = vec![File::new(body)];
        files.extend(options.change.clone().map(|(_, body)| File::new(body)));
        files.extend(options.main.clone().map(File::new));
        let shared = Arc::new(Shared {
            files,
            rules: Mutex::new(options.faults.clone()),
            options,
            hub_seen: Mutex::default(),
            cdn_seen: Mutex::default(),
            lookups: AtomicUsize::new(0),
            signed: AtomicUsize::new(0),
            lapsed_below: AtomicUsize::new(0),
            cdn_origin,
        });
        let tasks = [
            tokio::spawn(serve(hub, Side::Hub, Arc::clone(&shared))),
            tokio::spawn(serve(cdn, Side::Cdn, Arc::clone(&shared))),
        ];
        Self {
            hub_origin,
            shared,
            tasks,
        }
    }

    /// The file's address on the Hub at [`COMMIT`]:
    /// `<hub>/owner/repo/resolve/<commit>/model.gguf`.
    pub(crate) fn resolve_url(&self) -> String {
        self.resolve_url_at(COMMIT)
    }

    /// The file's address on the Hub at `revision`.
    pub(crate) fn resolve_url_at(&self, revision: &str) -> String {
        format!("{}{}", self.hub_origin, resolve_path(revision))
    }

    /// `http://127.0.0.1:<port>` of the Hub.
    pub(crate) fn hub_origin(&self) -> &str {
        &self.hub_origin
    }

    /// `http://127.0.0.1:<port>` of the CDN.
    pub(crate) fn cdn_origin(&self) -> &str {
        &self.shared.cdn_origin
    }

    /// The SHA-256 of the file the pair started with, as hex: the file at
    /// [`COMMIT`].
    pub(crate) fn sha256(&self) -> &str {
        &self.shared.files[0].sha256
    }

    /// The SHA-256 of the file `main` holds, as hex.
    pub(crate) fn main_sha256(&self) -> &str {
        let main = self.shared.options.main.is_some();
        &self.shared.files[if main { self.shared.files.len() - 1 } else { 0 }].sha256
    }

    /// Lapse every CDN address given so far: each is refused with `403`
    /// from now on. The next lookup gives one that works.
    pub(crate) fn lapse(&self) {
        self.shared.lapse();
    }

    /// Every request the Hub has received, in arrival order.
    pub(crate) fn hub_seen(&self) -> Vec<Seen> {
        self.shared.hub_seen.lock().unwrap().clone()
    }

    /// Every request the CDN has received, in arrival order.
    pub(crate) fn cdn_seen(&self) -> Vec<Seen> {
        self.shared.cdn_seen.lock().unwrap().clone()
    }

    /// How many requests the Hub has received.
    pub(crate) fn hub_count(&self) -> usize {
        self.shared.hub_seen.lock().unwrap().len()
    }

    /// How many requests the CDN has received.
    pub(crate) fn cdn_count(&self) -> usize {
        self.shared.cdn_seen.lock().unwrap().len()
    }

    /// How many `resolve/` requests the Hub has received, refused ones
    /// included.
    pub(crate) fn resolves(&self) -> usize {
        self.shared.lookups.load(Ordering::SeqCst)
    }

    /// The `Range` of each request the CDN has received, in arrival order.
    pub(crate) fn cdn_ranges(&self) -> Vec<Option<String>> {
        self.cdn_seen().into_iter().map(|seen| seen.range).collect()
    }

    /// Whether any request to the CDN carried `Authorization`.
    pub(crate) fn cdn_saw_authorization(&self) -> bool {
        self.cdn_seen().iter().any(|seen| seen.authorization)
    }
}

impl Drop for HubPair {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

fn resolve_path(revision: &str) -> String {
    format!("/owner/repo/resolve/{revision}/{NAME}")
}

/// The revision a `resolve/` request for the file names, when it names
/// one the pair holds the file at.
fn revision_asked(path: &str) -> Option<&str> {
    let revision = path
        .strip_prefix("/owner/repo/resolve/")?
        .strip_suffix(&format!("/{NAME}"))?;
    [COMMIT, "main"].into_iter().find(|held| *held == revision)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

async fn bind() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral loopback port");
    let origin = format!("http://{}", listener.local_addr().expect("bound address"));
    (listener, origin)
}

#[derive(Clone, Copy)]
enum Side {
    Hub,
    Cdn,
}

/// Take connections until aborted; a failed accept is passed over. The
/// connections' tasks live in a set this task owns, so aborting it closes
/// every one, a stalled one too.
async fn serve(listener: TcpListener, side: Side, shared: Arc<Shared>) {
    let mut connections = JoinSet::new();
    loop {
        let Ok(incoming) = gglib_test_http::incoming(&listener).await else {
            continue;
        };
        while connections.try_join_next().is_some() {}
        let shared = Arc::clone(&shared);
        connections.spawn(async move {
            let Ok((request, mut stream)) = incoming.request().await else {
                return;
            };
            let seen = match side {
                Side::Hub => &shared.hub_seen,
                Side::Cdn => &shared.cdn_seen,
            };
            seen.lock().unwrap().push(Seen {
                path: request.path.clone(),
                range: request.header("range").map(str::to_owned),
                authorization: request.header("authorization").is_some(),
            });
            let _ = match side {
                Side::Hub => hub(&shared, &request, &mut stream).await,
                Side::Cdn => cdn(&shared, &request, &mut stream).await,
            };
        });
    }
}

async fn hub(shared: &Shared, request: &Request, stream: &mut TcpStream) -> io::Result<()> {
    let options = &shared.options;
    let limit: Vec<_> = options
        .rate_limit
        .iter()
        .map(|value| ("RateLimit", value.clone()))
        .collect();
    if let Some(revision) = revision_asked(&request.path) {
        let n = shared.lookups.fetch_add(1, Ordering::SeqCst);
        match &options.refuse {
            Some((refused, Refusal::Limited { t })) if refused.contains(&n) => {
                return refuse_limited(stream, *t).await;
            }
            Some((refused, Refusal::Status(code))) if refused.contains(&n) => {
                let status = format!("{code} Refused");
                return answer(
                    stream,
                    &status,
                    &limit,
                    b"Access to this repo is restricted.",
                )
                .await;
            }
            _ => {}
        }
        let changed = options.change.as_ref().is_some_and(|(from, _)| n >= *from);
        let file = match &options.main {
            Some(_) if revision == "main" => shared.files.last().expect("main's file"),
            _ => &shared.files[usize::from(changed)],
        };
        let mut headers = limit;
        if options.small_file {
            let blob = &file.blob;
            let location = format!("{CACHE}{blob}/{NAME}?etag=%22{blob}%22");
            headers.push(("Location", location));
            headers.push(("X-Linked-Etag", format!("\"{blob}\"")));
            headers.push(("X-Linked-Size", file.body.len().to_string()));
            return answer(stream, "307 Temporary Redirect", &headers, b"").await;
        }
        let signature = shared.signed.fetch_add(1, Ordering::SeqCst);
        let location = format!("{}/xet/{}?sig={signature}", shared.cdn_origin, file.xet);
        headers.push(("Location", location));
        headers.push(("Accept-Ranges", "bytes".to_owned()));
        headers.push(("X-Linked-Etag", format!("\"{}\"", file.sha256)));
        let size = match options.linked_size {
            Some((from, size)) if n >= from => size,
            _ => file.body.len() as u64,
        };
        headers.push(("X-Linked-Size", size.to_string()));
        return answer(stream, "302 Found", &headers, b"").await;
    }
    let cached = request
        .path
        .strip_prefix(CACHE)
        .map(|rest| rest.split_once('?').map_or(rest, |(path, _)| path))
        .and_then(|rest| rest.strip_suffix(&format!("/{NAME}")))
        .and_then(|blob| shared.files.iter().find(|file| file.blob == blob));
    match cached {
        Some(file) if options.small_file => {
            send_file(stream, request, &file.body, &limit, None).await
        }
        _ => answer(stream, "404 Not Found", &limit, b"").await,
    }
}

/// The refusal Hugging Face answered a spent allowance with on 2026-11-23,
/// as `native_tests.rs` writes it, shortened.
async fn refuse_limited(stream: &mut TcpStream, t: u64) -> io::Result<()> {
    let headers = [
        ("Content-Type", "application/json; charset=utf-8".to_owned()),
        ("RateLimit", format!("\"resolvers\";r=0;t={t}")),
        (
            "RateLimit-Policy",
            "\"fixed window\";\"resolvers\";q=3000;w=300".to_owned(),
        ),
        ("Retry-After", t.to_string()),
    ];
    let body = format!("{{\"error\":\"We had to rate limit your IP.\",\"retryAfter\":{t}}}");
    answer(stream, "429 Too Many Requests", &headers, body.as_bytes()).await
}

async fn cdn(shared: &Shared, request: &Request, stream: &mut TcpStream) -> io::Result<()> {
    let Some((xet, signature)) = request
        .path
        .strip_prefix("/xet/")
        .and_then(|rest| rest.split_once("?sig="))
    else {
        return answer(stream, "404 Not Found", &[], b"").await;
    };
    let Some(file) = shared.files.iter().find(|file| file.xet == xet) else {
        return answer(stream, "404 Not Found", &[], b"").await;
    };
    let given = shared.signed.load(Ordering::SeqCst);
    let lapsed = shared.lapsed_below.load(Ordering::SeqCst);
    if !signature
        .parse()
        .is_ok_and(|n: usize| (lapsed..given).contains(&n))
    {
        return answer(stream, "403 Forbidden", &[], b"Request has expired").await;
    }
    let fault = faults::pick(&shared.rules, request);
    if matches!(fault, Some(Fault::Lapse)) {
        shared.lapse();
        return answer(stream, "403 Forbidden", &[], b"Request has expired").await;
    }
    let etag = [("ETag", format!("\"{}\"", file.xet))];
    send_file(stream, request, &file.body, &etag, fault).await
}

/// The head of an answer. `Connection: close` on every one, because
/// `gglib-test-http` reads one request per connection: a second request on
/// the same stream would go unread.
fn head(status: &str, headers: &[(&str, String)], length: usize) -> String {
    let mut head = format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\n");
    for (name, value) in headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    head.push_str("Connection: close\r\n\r\n");
    head
}

async fn answer(
    stream: &mut TcpStream,
    status: &str,
    headers: &[(&str, String)],
    body: &[u8],
) -> io::Result<()> {
    stream
        .write_all(head(status, headers, body.len()).as_bytes())
        .await?;
    stream.write_all(body).await?;
    stream.flush().await
}

#[cfg(test)]
#[path = "hub_pair_tests.rs"]
mod tests;
