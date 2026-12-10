//! Where one pass's bytes go, whichever way they are fetched.
//!
//! A [`Feed`] holds the one writer of the part, which takes the file's bytes
//! strictly in the order they are handed over, and the two counts the row
//! is told: the bytes on disk, which stand at the in-order front edge, and
//! the bytes received from the network, handed over or not. One connection
//! (`one_connection.rs`) and ranges at once (`ranges.rs`) both feed it, and
//! read their answers with [`next_bytes`], bounded by the quiet time, and
//! stop at [`cancelled`].

use std::time::Duration;

use bytes::Bytes;
use reqwest::Response;
use sha2::Sha256;

use super::native::{NativeDownload, NativeError, describe};
use super::part_writer::{PartWriter, SinkClosed};
use super::progress::RawProgress;
use gglib_core::download::ProgressThrottle;

/// Where one pass's bytes go: the one writer of the part, strictly in the
/// order they are handed over, and the two counts the row is told.
pub(super) struct Feed<'r> {
    req: &'r NativeDownload<'r>,
    part: PartWriter,
    /// Bytes received by the passes before this one.
    received_before: u64,
    total: Option<u64>,
    // Per-chunk reporting hammered the watch channel thousands of times a
    // second; consumers sample every 250ms anyway. 100ms keeps the final
    // display one tick fresh while shedding ~99% of the sends.
    throttle: ProgressThrottle,
    /// The file's bytes handed to the writer, those on disk before the pass
    /// with them: the front edge.
    written: u64,
    /// Bytes this pass has received from the network, handed over or not.
    received: u64,
}

/// What a pass left once its writer is finished.
pub(super) struct Fed {
    /// The hash of every byte of the part, when it was hashed.
    pub(super) hasher: Option<Sha256>,
    /// The part's length: the front edge.
    pub(super) written: u64,
    /// Bytes this pass received from the network.
    pub(super) received: u64,
}

impl<'r> Feed<'r> {
    /// A feed of `part` from byte `start_at` of a file of `total` bytes,
    /// after `received_before` bytes received by the passes before. Its
    /// first report is unconditional: it says where a resume stands.
    pub(super) fn new(
        req: &'r NativeDownload<'r>,
        part: PartWriter,
        start_at: u64,
        received_before: u64,
        total: Option<u64>,
    ) -> Self {
        report(req, start_at, received_before, total);
        Self {
            req,
            part,
            received_before,
            total,
            throttle: ProgressThrottle::default_interval(),
            written: start_at,
            received: 0,
        }
    }

    /// The front edge: the byte of the file the next one handed over is.
    pub(super) const fn written(&self) -> u64 {
        self.written
    }

    /// Count `bytes` more received from the network.
    pub(super) const fn arrived(&mut self, bytes: u64) {
        self.received += bytes;
    }

    /// Hand `bytes`, the next of the file, to the writer. Each is awaited
    /// before the next is handed over.
    pub(super) async fn write(&mut self, bytes: Bytes) -> Result<(), SinkClosed> {
        #[cfg(test)]
        tests::slow_disk(self.req.dest).await;
        let len = bytes.len() as u64;
        self.part.write(bytes).await?;
        self.written += len;
        Ok(())
    }

    /// Report the counts, unless one was reported too lately.
    pub(super) fn tick(&mut self) {
        if self.throttle.should_emit() {
            self.report();
        }
    }

    /// Flush what was handed over, and report where the pass ended,
    /// unconditionally, so the last sample lands on the exact count instead
    /// of wherever the throttle last let one through.
    pub(super) async fn finish(self) -> Result<Fed, NativeError> {
        let hasher = self.part.finish().await?;
        report(
            self.req,
            self.written,
            self.received_before + self.received,
            self.total,
        );
        Ok(Fed {
            hasher,
            written: self.written,
            received: self.received,
        })
    }

    /// Flush what was handed over after a cancel, reporting nothing more.
    pub(super) async fn abandon(self) {
        let _ = self.part.finish().await;
    }

    fn report(&self) {
        report(
            self.req,
            self.written,
            self.received_before + self.received,
            self.total,
        );
    }
}

/// Tell `req`'s sink: `written` bytes of the file on disk, `received` off
/// the network over every pass of this call.
fn report(req: &NativeDownload<'_>, written: u64, received: u64, total: Option<u64>) {
    if let Some(cb) = req.progress.as_ref() {
        cb(RawProgress::new(written, received, total));
    }
}

/// The next bytes of `response`'s body, `None` at its end: quiet when
/// nothing comes for `quiet`, a network error when it breaks.
pub(super) async fn next_bytes(
    response: &mut Response,
    quiet: Duration,
) -> Result<Option<Bytes>, NativeError> {
    match tokio::time::timeout(quiet, response.chunk()).await {
        Err(_) => Err(NativeError::Quiet(quiet)),
        Ok(Err(e)) => Err(NativeError::Network(describe(&e))),
        Ok(Ok(piece)) => Ok(piece),
    }
}

/// Wait until `req` is cancelled; for ever when it cannot be.
pub(super) async fn cancelled(req: &NativeDownload<'_>) {
    match req.cancel.as_ref() {
        Some(cancel) => cancel.cancelled().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
#[path = "feed_tests.rs"]
pub(super) mod tests;
