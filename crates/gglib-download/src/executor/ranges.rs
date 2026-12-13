//! A file fetched as several ranges at once.
//!
//! One connection to the Hub's CDN runs at a fraction of the line. On
//! 2026-12-10, on one line, a script outside gglib asking one signed
//! address for 16 ranges at once was as fast as Hugging Face's Xet client,
//! where one connection ran at 13 to 22 MB/s. [`fetch`] asks for the file
//! left after the part in chunks, over the plan's connections, and hands
//! each chunk to the one in-order writer once every chunk before it has
//! been. No chunk is started at or beyond the window past the first not
//! yet handed over, so the chunks held in memory are bounded (by one more
//! while the chunk the writer waits on is asked for twice), and a slow
//! disk holds the requests back rather than letting them pile up.
//!
//! It writes, hashes, resumes, counts reconnects, waits out rate limits and
//! verifies nothing itself. A request that does not bring its chunk ends
//! the pass, unless another request for the same chunk is still under way
//! (a changed file, the Hub's rate limit and a cancel end it all the same),
//! and the pass goes back to `download_gated` as one connection's does. The
//! only request asked again inside a pass is the chunk the writer waits on,
//! once, when it is slow.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use futures_util::future::{AbortHandle, Abortable, Aborted, BoxFuture, FutureExt};
use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::StatusCode;
use reqwest::header::CONTENT_RANGE;
use tokio::time::{Instant, MissedTickBehavior};

use super::address::{Address, Located};
use super::feed::{Feed, cancelled, next_bytes};
use super::native::{NativeDownload, NativeError, unchanged};
use super::source::refusal;

const MIB: u64 = 1024 * 1024;

/// How often the row is told the bytes received while no chunk is handed
/// over, so its speed moves while the writer waits.
const TICK: Duration = Duration::from_millis(100);

/// How a large file is fetched: over how many connections, in what pieces,
/// and how far ahead of the writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RangePlan {
    /// Requests under way at once. One fetches every file over one
    /// connection, as the transfer did before ranges.
    pub(crate) connections: usize,
    /// Bytes asked for in one request.
    pub(crate) chunk_bytes: u64,
    /// Chunks under way or finished and waiting, counted from the first not
    /// yet handed to the writer.
    pub(crate) window: usize,
    /// Ranges are asked for only when more than this is left after the
    /// part; less is fetched over one connection.
    pub(crate) least_left: u64,
    /// The least time before the chunk the writer waits on is asked for a
    /// second time.
    pub(crate) head_after: Duration,
}

impl RangePlan {
    /// One connection: no ranges are asked for at once.
    pub(crate) const fn one_connection() -> Self {
        Self::over(1)
    }

    /// `connections` at once, with a window twice as wide, 8 MiB chunks
    /// (measured no slower than 64 MiB ones), ranges for a file with more
    /// than 32 MiB left, and a slow chunk asked again after at least 2 s;
    /// one connection for one, or none.
    ///
    /// A window as wide as the connections leaves them idle behind one slow
    /// chunk: each finishes its own and has nothing it may start. On
    /// 2026-12-12, in a Linux container, one 14 GiB file ran at 60 and
    /// 69 MiB/s with a window of 16 chunks, 86 with 32 and 85 with 64, and
    /// the front edge stood still for 72 and 51 s of the first two against
    /// 1 or 2 s of the others. Of the windows tried, twice the connections
    /// is the least without the idling; none between was tried.
    pub(crate) const fn for_connections(connections: usize) -> Self {
        Self::over(if connections == 0 { 1 } else { connections })
    }

    const fn over(connections: usize) -> Self {
        Self {
            connections,
            chunk_bytes: 8 * MIB,
            window: connections * 2,
            least_left: 32 * MIB,
            head_after: Duration::from_secs(2),
        }
    }

    /// Whether this plan fetches over one connection only.
    pub(super) const fn is_one_connection(&self) -> bool {
        self.connections <= 1
    }
}

/// Fetch the file `there`, `size` bytes long, from the feed's front edge
/// to its end, over `plan`, from the address `address` remembers, handing
/// each chunk to `feed` in order.
///
/// Ends at the file's end, or at the first request that does not bring its
/// chunk while no other request for it is under way. Then its error is the
/// pass's: the other requests are dropped, and the chunks finished and next
/// in line are handed over before it returns, so the next pass does not
/// ask for them again; a cancel meanwhile stops them and is the end
/// instead. A cancel ends it at once, or, while a chunk is being
/// handed to the writer, once it has been. The bytes received, handed over
/// or not, are counted in `feed`.
pub(super) async fn fetch(
    address: &Address<'_>,
    req: &NativeDownload<'_>,
    plan: RangePlan,
    there: &Located,
    size: u64,
    feed: &mut Feed<'_>,
) -> Result<(), NativeError> {
    let arrived = AtomicU64::new(0);
    let asker = Asker {
        address,
        req,
        there,
        size,
        chunks: Chunks::new(feed.written(), size, plan.chunk_bytes),
        arrived: &arrived,
    };
    let mut window = Window::new(plan, asker.chunks.count);
    let mut fetched = run(&asker, req, &mut window, feed).await;
    // The requests still under way are dropped, and their connections with
    // them.
    window.running = FuturesUnordered::new();
    if fetched
        .as_ref()
        .is_err_and(|ended| !matches!(ended, NativeError::Cancelled))
    {
        fetched = flush(req, &mut window, feed).await.and(fetched);
    }
    drop(window);
    feed.arrived(arrived.swap(0, Ordering::Relaxed));
    fetched
}

/// Start, hand over and wait, until the file is handed over or the pass
/// ends.
async fn run<'s>(
    asker: &'s Asker<'_>,
    req: &NativeDownload<'_>,
    window: &mut Window<'s>,
    feed: &mut Feed<'_>,
) -> Result<(), NativeError> {
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        window.fill(asker);
        if let Some(bytes) = window.done.remove(&window.front) {
            if !hand_over(bytes, req, window, feed).await? {
                // The sink died; finishing the writer gives the real I/O
                // error.
                return Ok(());
            }
        } else {
            if window.front >= window.count {
                return Ok(());
            }
            let due = window.head_due();
            tokio::select! {
                biased;
                () = cancelled(req) => return Err(NativeError::Cancelled),
                Some(end) = window.running.next() => window.take(end)?,
                () = tokio::time::sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                    window.ask_head_again(asker);
                }
                _ = ticker.tick() => {}
            }
        }
        feed.arrived(asker.arrived.swap(0, Ordering::Relaxed));
        feed.tick();
    }
}

/// Hand `bytes`, the chunk at the front, to the writer, the requests under
/// way read all the while, so their quiet time measures their sockets and
/// not the disk. `false` when the writer has stopped taking bytes.
///
/// A request that ends the pass, or a cancel, ends it once the chunk is
/// handed over: a chunk half handed over would leave the part longer than
/// the count of bytes the next pass carries on from.
async fn hand_over(
    bytes: Bytes,
    req: &NativeDownload<'_>,
    window: &mut Window<'_>,
    feed: &mut Feed<'_>,
) -> Result<bool, NativeError> {
    let handing = feed.write(bytes);
    tokio::pin!(handing);
    let mut ended = None;
    let handed = loop {
        tokio::select! {
            biased;
            handed = &mut handing => break handed,
            () = cancelled(req), if ended.is_none() => ended = Some(NativeError::Cancelled),
            Some(end) = window.running.next(), if ended.is_none() => {
                ended = window.take(end).err();
            }
        }
    };
    if handed.is_err() {
        return Ok(false);
    }
    window.front += 1;
    ended.map_or(Ok(true), Err)
}

/// Hand over the chunks finished and next in line, after an error, until a
/// cancel: then stop, and end in [`NativeError::Cancelled`] rather than the
/// error.
async fn flush(
    req: &NativeDownload<'_>,
    window: &mut Window<'_>,
    feed: &mut Feed<'_>,
) -> Result<(), NativeError> {
    let stop = || {
        req.cancel
            .as_ref()
            .is_some_and(tokio_util::sync::CancellationToken::is_cancelled)
    };
    while let Some(bytes) = window.done.remove(&window.front) {
        if stop() {
            return Err(NativeError::Cancelled);
        }
        if feed.write(bytes).await.is_err() {
            return Ok(());
        }
        window.front += 1;
    }
    if stop() {
        return Err(NativeError::Cancelled);
    }
    Ok(())
}

/// The file left after the part, in chunks.
struct Chunks {
    /// The byte of the file the first chunk starts at: the part's length.
    start: u64,
    /// The file's size.
    size: u64,
    /// Bytes in a chunk; the last may be shorter.
    bytes: u64,
    /// How many chunks there are.
    count: usize,
}

impl Chunks {
    fn new(start: u64, size: u64, bytes: u64) -> Self {
        let bytes = bytes.max(1);
        let count = size.saturating_sub(start).div_ceil(bytes);
        Self {
            start,
            size,
            bytes,
            count: usize::try_from(count).unwrap_or(usize::MAX),
        }
    }

    /// The first and last byte of chunk `index`, both included.
    fn bounds(&self, index: usize) -> (u64, u64) {
        let first = self.start + index as u64 * self.bytes;
        (first, (first + self.bytes).min(self.size) - 1)
    }
}

/// What each request of a pass is asked with.
struct Asker<'a> {
    address: &'a Address<'a>,
    req: &'a NativeDownload<'a>,
    /// The file's address, digest and size as the lookup gave them.
    there: &'a Located,
    /// The file's size, which every answer must agree with.
    size: u64,
    chunks: Chunks,
    /// Bytes received by every request, since the feed last counted them.
    arrived: &'a AtomicU64,
}

/// How one request ended.
struct Asked {
    /// The chunk it asked for.
    index: usize,
    /// How long it took.
    took: Duration,
    /// The chunk's bytes, or why there are none.
    bytes: Result<Bytes, NativeError>,
}

impl Asker<'_> {
    /// Ask for chunk `index`.
    async fn ask(&self, index: usize) -> Asked {
        let began = Instant::now();
        let (first, last) = self.chunks.bounds(index);
        let bytes = self.bytes(first, last).await;
        Asked {
            index,
            took: began.elapsed(),
            bytes,
        }
    }

    /// Bytes `first` to `last` of the file, both included, from an answer
    /// that is of the same file, says it is exactly those bytes of it, and
    /// brings exactly that many.
    async fn bytes(&self, first: u64, last: u64) -> Result<Bytes, NativeError> {
        let answer = self.address.range(first, last).await?;
        // A lookup after a lapse can find a changed file: its answer is of
        // that file, whatever it says.
        unchanged(
            (self.there.digest.as_deref(), Some(self.size)),
            (answer.digest.as_deref(), answer.size),
        )?;
        let mut response = answer.response;
        let status = response.status();
        if status == StatusCode::OK {
            return Err(NativeError::RangeIgnored);
        }
        // One of the thousands of ranges of a large file failing for now
        // ends the pass, not the download.
        if status.is_server_error() {
            return Err(NativeError::Busy(format!(
                "the server failed a range ({})",
                status.as_u16()
            )));
        }
        if status != StatusCode::PARTIAL_CONTENT {
            return Err(refusal(status, self.req));
        }
        let asked = format!("bytes {first}-{last}/{}", self.size);
        let said = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok());
        if said.map(str::trim) != Some(asked.as_str()) {
            return Err(NativeError::Refused(format!(
                "asked for {asked}, and the server's answer said {}",
                said.unwrap_or("nothing of where it starts")
            )));
        }

        let len = last - first + 1;
        let mut body = BytesMut::with_capacity(usize::try_from(len).unwrap_or(0));
        let quiet = self.req.stall_after;
        while let Some(piece) = next_bytes(&mut response, quiet).await? {
            self.arrived
                .fetch_add(piece.len() as u64, Ordering::Relaxed);
            if (body.len() + piece.len()) as u64 > len {
                return Err(NativeError::Refused(format!(
                    "asked for {asked}, and the server sent more"
                )));
            }
            body.extend_from_slice(&piece);
        }
        if body.len() as u64 != len {
            return Err(NativeError::Refused(format!(
                "asked for {asked}, and the server sent {} bytes",
                body.len()
            )));
        }
        Ok(body.freeze())
    }
}

/// The chunks of one pass: those under way, those finished and waiting
/// their turn, and how far the writer has got.
struct Window<'s> {
    plan: RangePlan,
    /// How many chunks the pass has.
    count: usize,
    /// The first chunk not yet handed to the writer.
    front: usize,
    /// The first chunk not yet asked for.
    next: usize,
    /// The requests under way. One dropped for its twin ends `Aborted`.
    running: FuturesUnordered<Abortable<BoxFuture<'s, Asked>>>,
    /// Each chunk under way, and its requests.
    asks: BTreeMap<usize, Asking>,
    /// Chunks finished, waiting until every chunk before them is handed
    /// over.
    done: BTreeMap<usize, Bytes>,
    /// How long each chunk finished so far took.
    took: Vec<Duration>,
    /// The chunk asked for a second time, when one has been.
    doubled: Option<usize>,
}

impl<'s> Window<'s> {
    fn new(plan: RangePlan, count: usize) -> Self {
        Self {
            plan,
            count,
            front: 0,
            next: 0,
            running: FuturesUnordered::new(),
            asks: BTreeMap::new(),
            done: BTreeMap::new(),
            took: Vec::new(),
            doubled: None,
        }
    }

    /// Ask for chunk `index`.
    fn ask(&mut self, asker: &'s Asker<'_>, index: usize) {
        let (handle, registration) = AbortHandle::new_pair();
        self.running
            .push(Abortable::new(asker.ask(index).boxed(), registration));
        let asking = self.asks.entry(index).or_insert_with(|| Asking {
            sent: Instant::now(),
            live: 0,
            handles: Vec::new(),
        });
        asking.live += 1;
        asking.handles.push(handle);
    }

    /// Ask for every chunk the connections and the window allow.
    fn fill(&mut self, asker: &'s Asker<'_>) {
        let window = self.plan.window.max(1);
        while self.next < self.count
            && self.next < self.front + window
            && self.running.len() < self.plan.connections.max(1)
        {
            self.ask(asker, self.next);
            self.next += 1;
        }
        debug_assert!(
            self.next - self.front <= window,
            "{} chunks held or under way, in a window of {window}",
            self.next - self.front
        );
    }

    /// Take a request's end: its chunk, when it is the first of its twins
    /// to bring it, the other dropped; or its error, which ends the pass
    /// when no other request for the chunk is still under way, and is
    /// passed over when one is, unless it is a changed file, the Hub's rate
    /// limit or a cancel. One dropped, or late for a chunk its twin
    /// brought, is passed over.
    fn take(&mut self, ended: Result<Asked, Aborted>) -> Result<(), NativeError> {
        let Ok(Asked { index, took, bytes }) = ended else {
            return Ok(());
        };
        let Some(asking) = self.asks.get_mut(&index) else {
            return Ok(());
        };
        asking.live -= 1;
        let bytes = match bytes {
            Ok(bytes) => bytes,
            // A changed file, the Hub's rate limit and a cancel end the
            // pass whatever the other request is doing.
            Err(ended)
                if asking.live > 0
                    && !matches!(
                        ended,
                        NativeError::Changed(_)
                            | NativeError::RateLimited(_)
                            | NativeError::Cancelled
                    ) =>
            {
                return Ok(());
            }
            Err(ended) => return Err(ended),
        };
        if let Some(asking) = self.asks.remove(&index) {
            for twin in asking.handles {
                twin.abort();
            }
        }
        self.took.push(took);
        self.done.insert(index, bytes);
        Ok(())
    }

    /// When the chunk at the front is to be asked for a second time: it is
    /// the only one under way, nothing more can be started, it has not been
    /// asked twice, and it has taken three times as long as the median
    /// chunk so far, and at least the plan's least.
    fn head_due(&self) -> Option<Instant> {
        if self.doubled == Some(self.front) || self.running.len() >= self.plan.connections {
            return None;
        }
        let sent = self.asks.get(&self.front)?.sent;
        let nothing_to_start =
            self.next >= self.count || self.next >= self.front + self.plan.window.max(1);
        if !nothing_to_start || self.asks.len() > 1 {
            return None;
        }
        let wait = median(&self.took)
            .saturating_mul(3)
            .max(self.plan.head_after);
        Some(sent + wait)
    }

    /// Ask for the chunk at the front a second time, on another connection.
    fn ask_head_again(&mut self, asker: &'s Asker<'_>) {
        self.doubled = Some(self.front);
        self.ask(asker, self.front);
    }
}

/// One chunk under way.
struct Asking {
    /// When it was first asked for.
    sent: Instant,
    /// Its requests still under way.
    live: usize,
    /// Its requests, to drop the others once one brings it.
    handles: Vec<AbortHandle>,
}

/// The median of `took`; nothing for none.
fn median(took: &[Duration]) -> Duration {
    let mut sorted = took.to_vec();
    sorted.sort_unstable();
    sorted.get(sorted.len() / 2).copied().unwrap_or_default()
}

#[cfg(test)]
#[path = "ranges_tests.rs"]
mod tests;
