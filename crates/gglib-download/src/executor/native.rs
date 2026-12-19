//! Native Rust HTTP downloader.
//!
//! Streams a file over HTTPS with `reqwest`, over one connection or, for a
//! large file on the Hub's CDN when the plan allows, as several ranges at
//! once (`ranges.rs`); resumes an interrupted transfer with a ranged GET,
//! hashes as it goes, and renames into place only once the bytes have been
//! verified against the SHA-256 the download was resolved with. This is the default download path — it needs nothing on the
//! machine beyond the gglib binary itself.

use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::header::{CONTENT_RANGE, HeaderMap};
use reqwest::{Client, Url};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use super::address::Address;
use super::feed::Feed;
use super::limited::Limited;
use super::one_connection;
use super::part_writer::PartWriter;
use super::progress::{NoticeCallback, RawCallback};
use super::ranges::{self, RangePlan};
use super::source::{self, Feeder, Pass};
use gglib_core::download::{format_duration, format_size};
use gglib_core::hub_limit::{HubGate, HubLimit, LIMITED_IN_A_ROW};
use gglib_core::ports::DESKTOP_DOWNLOAD_CONNECTIONS;

/// Suffix for the in-progress file that sits beside the final destination.
const PART_SUFFIX: &str = ".part";

/// The only header that carries the file's SHA-256.
///
/// `HuggingFace` sets this on the **redirect** its `resolve/` endpoint returns,
/// alongside the `Location` pointing at the CDN. It is the only header read
/// for a digest: the CDN's own `ETag` is the Xet block hash (the same value
/// that appears in the CDN URL path), which is 64 hex characters and so
/// indistinguishable from a SHA-256 by shape, but is *not* the hash of the
/// file's bytes. One that names other bytes than the download's own SHA-256
/// refuses the transfer before a byte is taken; the bytes themselves are
/// always checked against the download's own.
const X_LINKED_ETAG: &str = "x-linked-etag";

/// How long a connection may send nothing before it is dropped and the
/// transfer carries on over a new one, from the bytes it has.
///
/// The Hub's CDN sends a file without pause, and TCP itself recovers a lost
/// packet within a few seconds, so half a minute of nothing is a connection
/// that has gone quiet and will not come back (#2061: one stayed quiet for
/// good at 3.85 GiB while a fresh one ran at 14.5 MB/s). It is short enough
/// that a user sees the reconnect before wondering.
pub(crate) const STALL_AFTER: Duration = Duration::from_secs(30);

/// How long a connection is given to open. Shorter than [`STALL_AFTER`], so a
/// connection that will not open ends with the client's own error and is
/// never taken for a quiet one. (A refused connection ends sooner: at once
/// on Unix, after a few seconds of retried attempts on Windows.)
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

/// Reconnects after a lost connection before the download gives up.
///
/// They count only while nothing arrives: a connection that took the part
/// further before it was lost starts the count again. Each lost connection
/// that brought nothing spans at least [`STALL_AFTER`] before the next, so a
/// download whose connection goes quiet gives up two minutes after its last
/// byte when the reconnects open and go quiet too (four quiet times, and a
/// little more when they are slow to open), a minute and a half after when
/// they cannot be opened (the last is not waited out), and one whose
/// connection broke, a minute after. The give-up sentence says which.
pub(crate) const STALL_RECONNECTS: u32 = 3;

/// Block read at a time when a part on disk is hashed, between two checks
/// for a cancel.
const HASH_BLOCK_BYTES: usize = 1024 * 1024;

/// Errors from the native download path.
#[derive(Error, Debug)]
pub(crate) enum NativeError {
    /// The remote returned 404.
    #[error("Not found: {0}")]
    NotFound(String),

    /// The remote returned a non-success status other than 404.
    #[error("HTTP {status}: {message}")]
    Http {
        /// The status code returned.
        status: u16,
        /// Detail for the user.
        message: String,
    },

    /// The transfer itself failed (DNS, TLS, connection reset, timeout).
    #[error("Network error: {0}")]
    Network(String),

    /// The server answered with something that cannot be used, and asking
    /// again would get the same: a part that cannot be placed in the file,
    /// a redirect that goes nowhere.
    #[error("Network error: {0}")]
    Refused(String),

    /// The bytes on disk do not hash to the SHA-256 the download was
    /// resolved with.
    #[error("Checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch {
        /// The SHA-256 the download was resolved with.
        expected: String,
        /// Digest actually computed over the received bytes.
        actual: String,
    },

    /// The Hub said, before any byte was taken, that the file it serves is
    /// of another SHA-256 than the download's own.
    #[error("the Hub gives other bytes: {given}, not {listed}")]
    OtherBytes {
        /// The SHA-256 the download was resolved with.
        listed: String,
        /// The SHA-256 the Hub's answer gave.
        given: String,
    },

    /// The completed file is not the size the catalog said it would be.
    #[error("Size mismatch: expected {expected} bytes, got {actual}")]
    SizeMismatch {
        /// Size from `HuggingFace` metadata.
        expected: u64,
        /// Size actually written to disk.
        actual: u64,
    },

    /// A filesystem operation failed.
    #[error("I/O error ({operation}): {message}")]
    Io {
        /// What was being attempted.
        operation: String,
        /// The underlying error.
        message: String,
    },

    /// The redirect chain never terminated at a real response.
    #[error("Too many redirects for {0}")]
    TooManyRedirects(String),

    /// The caller cancelled the download.
    #[error("download cancelled by user")]
    Cancelled,

    /// The file at the destination may not be replaced now, as this says:
    /// a model being served uses it. The verified part is kept.
    #[error("{0}")]
    InUse(String),

    /// A server on another origin than the one asked, a CDN, refused a
    /// request for now (429), or failed a request for a range (5xx), one of
    /// thousands a large file is asked in. It is not the Hub's rate limit:
    /// the transfer
    /// reconnects as after a lost connection, and this never leaves
    /// [`download_gated`], whose count of reconnects ends it in
    /// [`NativeError::Stalled`].
    #[error("{0}")]
    Busy(String),

    /// One connection sent nothing for the quiet time. The transfer drops it
    /// and carries on over another; this never leaves [`download_gated`].
    #[error("the connection sent nothing for {0:?}")]
    Quiet(Duration),

    /// A connection described a different file from the one the part holds
    /// the start of. The transfer starts the file over; this never leaves
    /// [`download_gated`].
    #[error("{0}")]
    Changed(String),

    /// A server answered a request for a range with the whole file (200):
    /// it does not honour ranges. The rest of the file comes over one
    /// connection; this never leaves [`download_gated`].
    #[error("the server answered a range with the whole file")]
    RangeIgnored,

    /// Hugging Face refused a request for its rate limit, as this limit
    /// states. The transfer waits it out and asks again; this never leaves
    /// [`download_gated`].
    #[error("Hugging Face's rate limit refused the download")]
    RateLimited(HubLimit),

    /// Hugging Face refused [`LIMITED_IN_A_ROW`] requests in a row for its
    /// rate limit, with nothing arriving between, so the download stopped.
    /// The part is kept for the next try.
    #[error(
        "Hugging Face kept rate limiting the download: it refused it {LIMITED_IN_A_ROW} times in a row"
    )]
    KeptLimited,

    /// Nothing arrived over [`STALL_RECONNECTS`] reconnects in a row, so the
    /// download stopped. The part is kept for the next try.
    #[error("no data arrived for {quiet:?}; {kept} bytes kept")]
    Stalled {
        /// Bytes of the file on disk.
        kept: u64,
        /// How long nothing arrived.
        quiet: Duration,
    },
}

impl NativeError {
    pub(super) fn io(operation: &str, e: &std::io::Error) -> Self {
        Self::Io {
            operation: operation.to_string(),
            message: e.to_string(),
        }
    }
}

/// One file to fetch.
pub(crate) struct NativeDownload<'a> {
    /// Fully-qualified URL of the file's bytes.
    pub url: &'a str,
    /// Final path. Bytes land at `<dest>.<first 16 of the SHA-256>.part`
    /// ([`part_path_for`]) until they are verified, so a part is carried on
    /// from only by a fetch of the same bytes.
    pub dest: &'a Path,
    /// The file's SHA-256, as the download was resolved with it: every byte
    /// is checked against it.
    pub sha256: String,
    /// Asked just before the verified part is renamed over a file already
    /// at `dest`; a refusal keeps the part.
    pub replace_guard: Option<super::ReplaceGuard>,
    /// Bearer token for private repositories.
    pub token: Option<&'a str>,
    /// Expected size from `HuggingFace` metadata, when known.
    pub expected_size: Option<u64>,
    /// Sink for the transfer's readings.
    pub progress: Option<RawCallback>,
    /// Cancellation token. A cancelled transfer leaves its `.part` file behind
    /// so the next attempt resumes rather than restarting.
    pub cancel: Option<CancellationToken>,
    /// Sink for notes that stand in for progress while there is none.
    pub notice: Option<NoticeCallback>,
    /// How long a connection may send nothing before it is dropped:
    /// [`STALL_AFTER`] in production, shorter in tests.
    pub stall_after: Duration,
    /// How many connections a large file is fetched over at once, and how
    /// (`ranges.rs`): one connection, unless the caller asks for more.
    pub ranges: RangePlan,
}

/// [`download_gated`] with a gate of its own, for a test that meets no
/// rate limit.
#[cfg(test)]
pub(crate) async fn download_file(
    client: &Client,
    req: &NativeDownload<'_>,
) -> Result<(), NativeError> {
    download_gated(client, req, &HubGate::new()).await
}

/// Download one file, resuming if a previous attempt left bytes behind, and
/// keeping the Hub's rate limit in `gate`.
///
/// A connection that sends nothing for `req.stall_after` is dropped, and the
/// transfer carries on from the bytes on disk over a new one, up to
/// [`STALL_RECONNECTS`] times in a row with nothing arriving; then it fails
/// with [`NativeError::Stalled`], keeping the part. Once the download has
/// had bytes or a quiet connection, a connection that breaks or will not
/// open is lost the same way (see [`Lost::after`]).
///
/// Each pass fetches over one connection or, when `req.ranges` allows and
/// the file is on another origin, as ranges at once; a server that answers
/// a range with the whole file is asked over one connection for the rest of
/// the call, spending no reconnect.
///
/// No request goes to the Hub while `gate` holds the allowance the file
/// counts against closed (one to a signed address [`Address`] remembers on
/// another origin is not the Hub's, and does not wait), and a refusal for
/// the rate limit is waited out, with the
/// time left on the row, and asked again, spending no reconnect; after
/// [`LIMITED_IN_A_ROW`] in a row it fails with [`NativeError::KeptLimited`]
/// (see [`Limited`]).
///
/// A part already as long as the file is checked first, with no request:
/// a fetch that ended verified but was not renamed into place is finished
/// by the rename alone.
///
/// On success the file exists at `req.dest` and no `.part` file remains. On a
/// verification failure the `.part` file is removed, because resuming onto
/// corrupt bytes would fail the same way forever.
pub(crate) async fn download_gated(
    client: &Client,
    req: &NativeDownload<'_>,
    gate: &HubGate,
) -> Result<(), NativeError> {
    let part_path = part_path_for(req.dest, &req.sha256);

    if let Some(parent) = req.dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| NativeError::io("create_dir", &e))?;
    }

    if whole_and_verified(req, &part_path).await? {
        return put_in_place(req, &part_path).await;
    }

    let mut carry = Carry {
        furthest: existing_len(&part_path),
        ..Carry::default()
    };
    let mut lost = Lost::default();
    let mut limited = Limited::default();
    let mut started_over = false;
    let mut plan = req.ranges;
    let address = Address::new(client, req, gate);
    let outcome = loop {
        let resume_from = existing_len(&part_path);
        // A resume reads the part through the hasher before any connection
        // opens, so no connection sits unread while gigabytes are hashed: a
        // server may reset one it is not read from.
        if carry.to_hash(resume_from) {
            notify(
                req,
                &format!(
                    "checking the {} already downloaded…",
                    format_size(resume_from)
                ),
            );
            let hasher = hash_part(&part_path, resume_from, req.cancel.as_ref()).await?;
            carry.hashed = Some((hasher, resume_from));
        }
        address.admit().await?;
        let began = tokio::time::Instant::now();
        let streamed =
            stream_to_part(&address, req, plan, &part_path, resume_from, &mut carry).await;
        let cause = match streamed {
            Ok(outcome) => break outcome,
            Err(NativeError::RangeIgnored) => {
                tracing::info!(
                    url = req.url,
                    "ranges are not honoured; one connection from here"
                );
                plan = RangePlan::one_connection();
                continue;
            }
            Err(NativeError::RateLimited(limit)) => {
                limited.after(req, gate, limit, carry.received).await?;
                continue;
            }
            Err(NativeError::Quiet(_)) => Cause::Quiet,
            // Another origin refused for now: reconnected after, on the
            // first connection too, since the host answered.
            Err(NativeError::Busy(why)) => {
                tracing::warn!(url = req.url, why, "download refused for now; reconnecting");
                Cause::Failed
            }
            // A connection that did not open, or broke, once this download
            // has had bytes or a quiet connection: the network dropped for a
            // while, as Wi-Fi does. The first connection of a download that
            // has had nothing ends the download, spending no reconnects: the
            // host may simply be wrong.
            Err(NativeError::Network(why)) if carry.received > 0 || lost.in_a_row > 0 => {
                tracing::warn!(url = req.url, why, "download connection failed");
                Cause::Failed
            }
            // The file is not the one the part holds the start of: start it
            // over rather than splice two files, once.
            Err(NativeError::Changed(why)) if !started_over => {
                started_over = true;
                tracing::warn!(url = req.url, why, "file changed between connections");
                std::fs::remove_file(&part_path).map_err(|e| NativeError::io("remove", &e))?;
                carry = Carry {
                    received: carry.received,
                    ..Carry::default()
                };
                notify(req, &format!("{why}; starting it over…"));
                continue;
            }
            Err(NativeError::Changed(why)) => {
                return Err(NativeError::Refused(format!(
                    "{why} again while it downloaded"
                )));
            }
            Err(e) => return Err(e),
        };
        lost.after(req, &part_path, &mut carry, cause, began)
            .await?;
    };

    verify(&part_path, req.expected_size, &req.sha256, &outcome.actual)?;

    put_in_place(req, &part_path).await
}

/// Rename the verified part over `req.dest`, after asking the replace guard
/// when a file is there already. A refusal leaves the part where it is.
async fn put_in_place(req: &NativeDownload<'_>, part_path: &Path) -> Result<(), NativeError> {
    if req.dest.exists() {
        super::may_replace(req.replace_guard.as_ref(), req.dest)
            .await
            .map_err(NativeError::InUse)?;
    }
    std::fs::rename(part_path, req.dest).map_err(|e| NativeError::io("rename", &e))
}

/// Whether the part at `part_path` holds the whole file, verified: as long
/// as the size known, and hashing to the download's SHA-256. A part of that
/// length that hashes to other bytes is removed, to be fetched again.
async fn whole_and_verified(
    req: &NativeDownload<'_>,
    part_path: &Path,
) -> Result<bool, NativeError> {
    let len = existing_len(part_path);
    if len == 0 || req.expected_size != Some(len) {
        return Ok(false);
    }
    notify(
        req,
        &format!("checking the {} already downloaded…", format_size(len)),
    );
    let actual = hex(&hash_part(part_path, len, req.cancel.as_ref())
        .await?
        .finalize());
    if actual.eq_ignore_ascii_case(&req.sha256) {
        return Ok(true);
    }
    std::fs::remove_file(part_path).map_err(|e| NativeError::io("remove", &e))?;
    Ok(false)
}

/// Refuse a transfer whose answer names `given` as the file's SHA-256 when
/// that is not the download's own: the Hub serves other bytes for it.
pub(super) fn refuse_other_bytes(
    req: &NativeDownload<'_>,
    given: Option<&str>,
) -> Result<(), NativeError> {
    match given {
        Some(given) if !given.eq_ignore_ascii_case(&req.sha256) => Err(NativeError::OtherBytes {
            listed: req.sha256.clone(),
            given: given.to_owned(),
        }),
        _ => Ok(()),
    }
}

/// What one connection hands the next, so a reconnect neither reads the part
/// through the hasher again, nor counts the bytes received from nothing,
/// nor appends the bytes of another file.
#[derive(Default)]
struct Carry {
    /// The hash of the part's first `.1` bytes, as the last connection left it.
    hashed: Option<(Sha256, u64)>,
    /// Bytes received from the network by the connections before this one.
    received: u64,
    /// The furthest the part has reached.
    furthest: u64,
    /// The file's digest, as the first connection that gave one gave it.
    digest: Option<String>,
    /// The file's size, as the first connection that gave one gave it.
    total: Option<u64>,
    /// A connection has answered with the file.
    answered: bool,
}

impl Carry {
    /// Take what this connection says of the file, or refuse it when that is
    /// not what an earlier connection said: the file changed on the server.
    fn same_file(
        &mut self,
        digest: Option<&String>,
        total: Option<u64>,
    ) -> Result<(), NativeError> {
        unchanged(
            (self.digest.as_deref(), self.total),
            (digest.map(String::as_str), total),
        )?;
        self.digest = self.digest.take().or_else(|| digest.cloned());
        self.total = self.total.or(total);
        self.answered = true;
        Ok(())
    }

    /// Whether a part of `len` bytes is to be read through the hasher before
    /// the next connection: it is not hashed to that length already.
    fn to_hash(&self, len: u64) -> bool {
        len > 0 && self.hashed.as_ref().is_none_or(|(_, at)| *at != len)
    }
}

/// Refuse what an answer says of the file, its digest and size, when it is
/// not what was said before (`was`): the file changed on the server. Each
/// is compared only when both say it.
pub(super) fn unchanged(
    was: (Option<&str>, Option<u64>),
    now: (Option<&str>, Option<u64>),
) -> Result<(), NativeError> {
    if let (Some(was), Some(now)) = (was.0, now.0) {
        if !was.eq_ignore_ascii_case(now) {
            return Err(NativeError::Changed(
                "the file changed on the server".to_string(),
            ));
        }
    }
    if let (Some(was), Some(now)) = (was.1, now.1) {
        if was != now {
            return Err(NativeError::Changed(format!(
                "the file on the server is now {now} bytes, not {was}"
            )));
        }
    }
    Ok(())
}

/// How a connection of a download in progress was lost.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// It sent nothing for the quiet time.
    Quiet,
    /// It did not open, or broke: an error rather than silence.
    Failed,
}

/// The connections a download has lost in a row with the part getting no
/// further, and how long nothing has arrived over them.
#[derive(Default)]
struct Lost {
    /// Connections lost in a row; reconnects so far, as the row counts them.
    in_a_row: u32,
    /// What lost the first of them, which the row's note names.
    first: Option<Cause>,
    /// Quiet times that have passed over them with nothing arriving.
    windows: u32,
}

impl Lost {
    /// A connection was lost by `cause`, having begun at `began`. Count it,
    /// and say on the row that the download reconnects; or, past
    /// [`STALL_RECONNECTS`], end it with [`NativeError::Stalled`].
    ///
    /// Bytes past the furthest the part has reached start the count again.
    /// Bytes that only make up what a server that ignored the range threw
    /// away are no progress. A connection that failed having brought
    /// nothing is tried again only once a quiet time has passed since it
    /// began, so a dropped network has the reconnects' whole span to come
    /// back in, and the download gives up after about the time it says.
    async fn after(
        &mut self,
        req: &NativeDownload<'_>,
        part_path: &Path,
        carry: &mut Carry,
        cause: Cause,
        began: tokio::time::Instant,
    ) -> Result<(), NativeError> {
        let reached = existing_len(part_path);
        let progressed = reached > carry.furthest;
        if progressed {
            carry.furthest = reached;
            *self = Self::default();
        }
        self.in_a_row += 1;
        let first = *self.first.get_or_insert(cause);
        if cause == Cause::Quiet {
            self.windows += 1;
        }
        if self.in_a_row > STALL_RECONNECTS {
            return Err(NativeError::Stalled {
                kept: reached,
                quiet: req.stall_after * self.windows,
            });
        }

        let n = self.in_a_row;
        tracing::warn!(
            url = req.url,
            reconnect = n,
            "download connection lost; reconnecting"
        );
        let why = match first {
            Cause::Quiet => format!(
                "no data for {}",
                format_duration(Some(req.stall_after.as_secs_f64()))
            ),
            Cause::Failed => "connection lost".to_string(),
        };
        notify(
            req,
            &format!("{why}, reconnecting ({n} of {STALL_RECONNECTS})…"),
        );

        if cause == Cause::Failed && !progressed {
            let pause = tokio::time::sleep_until(began + req.stall_after);
            match req.cancel.as_ref() {
                Some(cancel) => tokio::select! {
                    biased;
                    () = cancel.cancelled() => return Err(NativeError::Cancelled),
                    () = pause => {}
                },
                None => pause.await,
            }
            self.windows += 1;
        }
        Ok(())
    }
}

pub(super) fn notify(req: &NativeDownload<'_>, message: &str) {
    if let Some(notice) = req.notice.as_ref() {
        notice(message);
    }
}

/// What a completed transfer produced.
struct TransferOutcome {
    /// The SHA-256 of the whole part, as hex.
    actual: String,
}

/// Feed the `.part` file one pass's bytes, from one connection or from
/// ranges asked at once (`ranges.rs`), as `source.rs` decides.
///
/// Either way the bytes reach the one in-order writer through a [`Feed`],
/// set up here once. A connection that sends nothing for `req.stall_after`,
/// before its headers or between two reads, ends the pass in
/// [`NativeError::Quiet`], and one that breaks in
/// [`NativeError::Network`]; on these and every other end but a cancel,
/// what was handed over is flushed to the part, and its hash and the count
/// of bytes received are left in `carry`.
async fn stream_to_part(
    address: &Address<'_>,
    req: &NativeDownload<'_>,
    plan: RangePlan,
    part_path: &Path,
    resume_from: u64,
    carry: &mut Carry,
) -> Result<TransferOutcome, NativeError> {
    let placed = match source::place(address, req, plan, resume_from).await? {
        // The part holds the whole file already: nothing to transfer, go verify.
        Pass::Whole => return finish_without_transfer(req, part_path).await,
        Pass::Feed(placed) => placed,
    };
    carry.same_file(placed.digest.as_ref(), placed.total)?;
    let total = placed.total.or(req.expected_size);
    let appending = placed.start_at > 0;

    let carried = carry.hashed.take();
    let hasher = if appending {
        hasher_for_resume(req, part_path, resume_from, carried).await?
    } else {
        Sha256::new()
    };

    // Every exit below finishes the writer, which flushes whatever was
    // handed over; on errors and cancellation that keeps the `.part` file
    // resumable.
    let part = PartWriter::open(part_path, appending, hasher)?;
    let mut feed = Feed::new(req, part, placed.start_at, carry.received, total);

    let ended = match placed.feeder {
        Feeder::One(response) => one_connection::feed(response, req, &mut feed).await,
        Feeder::Ranges { there, size } => {
            ranges::fetch(address, req, plan, &there, size, &mut feed).await
        }
    };

    if matches!(ended, Err(NativeError::Cancelled)) {
        feed.abandon().await;
        return Err(NativeError::Cancelled);
    }
    let pass = feed.finish().await?;
    match ended {
        Ok(()) => Ok(TransferOutcome {
            actual: hex(&pass.hasher.finalize()),
        }),
        // Keep what was handed over, its hash and its count, for the next
        // pass.
        Err(lost) => {
            carry.hashed = Some((pass.hasher, pass.written));
            carry.received += pass.received;
            Err(lost)
        }
    }
}

/// The hasher for a resume from `resume_from`: the bytes already on disk are
/// part of the digest. The last connection's hash covers them when it
/// covered exactly these; otherwise they are read through the hasher, off
/// the async threads, with a note on the row while that runs.
async fn hasher_for_resume(
    req: &NativeDownload<'_>,
    part_path: &Path,
    resume_from: u64,
    carried: Option<(Sha256, u64)>,
) -> Result<Sha256, NativeError> {
    if let Some((hasher, len)) = carried {
        if len == resume_from {
            return Ok(hasher);
        }
    }
    notify(
        req,
        &format!(
            "checking the {} already downloaded…",
            format_size(resume_from)
        ),
    );
    hash_part(part_path, resume_from, req.cancel.as_ref()).await
}

/// A 206 must say where it starts, start where it was asked to, and, when
/// it says how long the file is and the size is known, say the same size.
/// Anything else would put its bytes at a place in the file nobody can
/// vouch for.
pub(super) fn check_range(
    headers: &HeaderMap,
    asked: u64,
    expected_size: Option<u64>,
) -> Result<(), NativeError> {
    let range = headers.get(CONTENT_RANGE).and_then(|v| v.to_str().ok());
    let Some(start) = range.and_then(parse_content_range_start) else {
        return Err(NativeError::Refused(format!(
            "asked for the file from byte {asked}, and the server did not say where its \
             answer starts"
        )));
    };
    if start != asked {
        return Err(NativeError::Refused(format!(
            "asked for the file from byte {asked}, and the server sent it from byte {start}"
        )));
    }
    let total = range.and_then(parse_content_range_total);
    if let (Some(total), Some(expected)) = (total, expected_size) {
        if total != expected {
            return Err(NativeError::Refused(format!(
                "the server's file is {total} bytes, not the {expected} expected"
            )));
        }
    }
    Ok(())
}

/// Build the HTTP client this module requires.
///
/// Automatic redirect following **must** be off: [`Address`] walks the chain
/// itself so the `X-Linked-Etag` on `HuggingFace`'s 302 survives to be
/// compared against. A client that follows redirects on its own hands this
/// module only the CDN's headers, where no trustworthy digest exists — and
/// verification silently turns into a no-op.
///
/// Tests construct their client through here too, so the two cannot drift.
pub(super) fn build_client() -> Client {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        // Bound connection establishment, but no overall request timeout:
        // multi-GB bodies legitimately stream for hours.
        .connect_timeout(CONNECT_TIMEOUT)
        // The desktop fetches a large file over as many connections to one
        // host at once (`ranges.rs`), and sharded models one file after
        // another from the same hosts: keeping them all warm skips a TLS
        // handshake per chunk and per shard.
        .pool_max_idle_per_host(DESKTOP_DOWNLOAD_CONNECTIONS)
        .pool_idle_timeout(std::time::Duration::from_secs(90))
        // A range per connection. A full build has reqwest's `http2` on
        // (another crate in the graph asks for it), and the CDN offers
        // HTTP/2: left to choose, the client carries every range as a
        // stream of one or two connections, at their rate.
        .http1_only()
        .build()
        .expect("default reqwest client builds")
}

/// A transport error in plain words: what failed, then the cause at the
/// bottom of its chain (`could not connect to huggingface.co: Network is
/// unreachable (os error 51)`), rather than reqwest's own `error sending
/// request for url (…)`, which names the address and not what went wrong.
pub(super) fn describe(e: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = e;
    while let Some(next) = cause.source() {
        cause = next;
    }
    let host = e
        .url()
        .and_then(Url::host_str)
        .unwrap_or("the server")
        .to_string();
    if e.is_connect() {
        format!("could not connect to {host}: {cause}")
    } else if e.is_body() || e.is_decode() {
        format!("the connection to {host} broke: {cause}")
    } else if std::ptr::addr_eq(cause, e) {
        e.to_string()
    } else {
        format!("the request to {host} failed: {cause}")
    }
}

/// Nothing to transfer: the server answered a range past the end (416), or
/// the part is as long as the file found. Hash whatever is on disk so
/// verification can still run against it.
async fn finish_without_transfer(
    req: &NativeDownload<'_>,
    part_path: &Path,
) -> Result<TransferOutcome, NativeError> {
    let len = existing_len(part_path);
    notify(
        req,
        &format!("checking the {} already downloaded…", format_size(len)),
    );
    let hasher = hash_part(part_path, len, req.cancel.as_ref()).await?;

    Ok(TransferOutcome {
        actual: hex(&hasher.finalize()),
    })
}

/// Check the finished `.part` file, whose bytes hash to `actual`, against
/// the download's SHA-256, `sha256`, and its size.
///
/// A digest that differs removes the `.part` file: resuming onto bytes that
/// are already known-bad would fail identically on every future attempt.
fn verify(
    part_path: &Path,
    expected_size: Option<u64>,
    sha256: &str,
    actual: &str,
) -> Result<(), NativeError> {
    // Short of the expected size means the transfer was cut off, and those
    // bytes are a valid prefix: they are kept so the next attempt resumes.
    // Longer means the file is not what the catalog described, and there is
    // nothing to salvage.
    if let Some(expected) = expected_size {
        let actual = existing_len(part_path);
        if actual != expected {
            if actual > expected {
                let _ = std::fs::remove_file(part_path);
            }
            return Err(NativeError::SizeMismatch { expected, actual });
        }
    }

    if !sha256.eq_ignore_ascii_case(actual) {
        let _ = std::fs::remove_file(part_path);
        return Err(NativeError::ChecksumMismatch {
            expected: sha256.to_owned(),
            actual: actual.to_owned(),
        });
    }

    Ok(())
}

// ============================================================================
// Helpers
// ============================================================================

/// Where the bytes of `dest` land until they are verified:
/// `<dest>.<first 16 hex digits of sha256>.part`, a name of the bytes
/// themselves, so only a fetch of the same bytes carries a part on, at
/// whatever commit. Sixteen keep a path short on Windows.
pub(super) fn part_path_for(dest: &Path, sha256: &str) -> PathBuf {
    let tag: String = sha256
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(16)
        .collect::<String>()
        .to_ascii_lowercase();
    let mut name = dest.as_os_str().to_os_string();
    if !tag.is_empty() {
        name.push(".");
        name.push(tag);
    }
    name.push(PART_SUFFIX);
    PathBuf::from(name)
}

/// Remove every part of `dest` but `keep`: `<dest>.part` and any
/// `<dest>.<tag>.part`. A fetch carries on from the part of its own bytes
/// only; another file's bytes are no start for it.
pub(super) fn remove_other_parts(dest: &Path, keep: &Path) {
    let (Some(dir), Some(name)) = (dest.parent(), dest.file_name()) else {
        return;
    };
    let prefix = format!("{}.", name.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let entry_name = entry.file_name();
        let entry_name = entry_name.to_string_lossy();
        let ours = entry_name.starts_with(&prefix) && entry_name.ends_with(PART_SUFFIX);
        if ours && entry.path() != keep {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Length of a file, or 0 if it is missing or unreadable.
pub(super) fn existing_len(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

/// The hash of the first `len` bytes of `path`, read on a blocking thread.
///
/// It reads a part a transfer resumes, whose bytes on disk are part of the
/// digest but were never streamed through the hasher, and a file already at
/// a download's destination. That is gigabytes on a large model: read on an
/// async thread, it held the thread that answers `/health` for 35 s
/// (#2061). A cancel stops the read between two blocks.
pub(super) async fn hash_part(
    path: &Path,
    len: u64,
    cancel: Option<&CancellationToken>,
) -> Result<Sha256, NativeError> {
    let path = path.to_path_buf();
    let cancel = cancel.cloned();
    tokio::task::spawn_blocking(move || {
        let mut hasher = Sha256::new();
        seed_hasher(&path, len, &mut hasher, cancel.as_ref())?;
        Ok(hasher)
    })
    .await
    .map_err(|e| NativeError::Io {
        operation: "read".to_string(),
        message: format!("hashing thread panicked: {e}"),
    })?
}

/// Feed the first `len` bytes of `path` through `hasher`, stopping with
/// [`NativeError::Cancelled`] once `cancel` fires. Blocking: see
/// [`hash_part`].
fn seed_hasher(
    path: &Path,
    len: u64,
    hasher: &mut Sha256,
    cancel: Option<&CancellationToken>,
) -> Result<(), NativeError> {
    let file = std::fs::File::open(path).map_err(|e| NativeError::io("open", &e))?;
    let mut reader = std::io::BufReader::with_capacity(HASH_BLOCK_BYTES, file.take(len));
    loop {
        // Called once before each block is read.
        #[cfg(test)]
        stall_tests::run_seed_probe(path);
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err(NativeError::Cancelled);
        }
        let block = reader.fill_buf().map_err(|e| NativeError::io("read", &e))?;
        if block.is_empty() {
            return Ok(());
        }
        hasher.update(block);
        let read = block.len();
        reader.consume(read);
    }
}

/// The SHA-256 the server says the file hashes to, if it gave a usable one.
///
/// Only [`X_LINKED_ETAG`] is read. Plain `ETag` is deliberately **not** a
/// fallback: `HuggingFace`'s CDN sets it to the Xet block hash, which is also 64
/// hex characters, so no shape check can tell the two apart. A response with
/// no `X-Linked-Etag`, or one that is a 40-hex git hash, yields `None`: the
/// transfer goes on, and the hash of its bytes decides.
pub(super) fn expected_digest(headers: &HeaderMap) -> Option<String> {
    headers
        .get(X_LINKED_ETAG)
        .and_then(|v| v.to_str().ok())
        .map(normalize_etag)
        .filter(|e| is_sha256_hex(e))
}

/// Strip a weak-validator prefix and surrounding quotes.
fn normalize_etag(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("W/")
        .trim_matches('"')
        .to_string()
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Total size of the whole file, from `Content-Range` if present (which is
/// authoritative on a partial response) or `Content-Length` plus what is already
/// on disk.
pub(super) fn total_size(headers: &HeaderMap, start_at: u64) -> Option<u64> {
    if let Some(total) = headers
        .get(CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_range_total)
    {
        return Some(total);
    }

    headers
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .map(|len| len + start_at)
}

/// Pull the start out of `bytes <start>-<end>/<total>`.
fn parse_content_range_start(value: &str) -> Option<u64> {
    value
        .trim()
        .strip_prefix("bytes ")?
        .split('-')
        .next()?
        .trim()
        .parse::<u64>()
        .ok()
}

/// Pull the total out of `bytes <start>-<end>/<total>`. A `*` total means the
/// server does not know it.
fn parse_content_range_total(value: &str) -> Option<u64> {
    value.rsplit('/').next()?.trim().parse::<u64>().ok()
}

/// `bytes` as lowercase hex.
pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

#[cfg(test)]
#[path = "native_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "native_stall_tests.rs"]
mod stall_tests;
