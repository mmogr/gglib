//! The one writer of a `.part` file.
//!
//! It takes the file's bytes strictly in the order they are handed over,
//! hashes them when it is given a hasher, and appends them to the part on a
//! blocking thread of its own, fed through a bounded queue, so network reads
//! overlap disk I/O instead of serializing with it, and no async worker
//! thread ever blocks on a syscall. Whatever fetches the bytes feeds it, and
//! every exit goes through [`PartWriter::finish`], which flushes what arrived;
//! on errors and cancellation that keeps the part resumable.

use std::io::{BufWriter, Write};
use std::path::Path;

use bytes::Bytes;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::native::NativeError;

/// Write buffer in front of the `.part` file.
///
/// Hyper hands the body over in ~8-16 KB chunks; writing each one straight to
/// the file costs a syscall per chunk. Batching them into 4 MB writes keeps
/// the sink thread almost always idle in `blocking_recv`, waiting.
const SINK_BUF_BYTES: usize = 4 * 1024 * 1024;

/// Chunks buffered between the network loop and the sink thread.
///
/// Deep enough to ride out a disk-latency spike without stalling the socket,
/// shallow enough that cancellation never waits on more than a few MB of
/// backlog draining.
const SINK_QUEUE_CHUNKS: usize = 32;

/// The most bytes one queued piece holds. A larger hand-over is split into
/// pieces of at most this, so the queue never holds more than
/// [`SINK_QUEUE_CHUNKS`] of them, 32 MiB, whatever hands the bytes over.
const PIECE_BYTES: usize = 1024 * 1024;

/// The sink thread has stopped taking bytes: the caller stops, and
/// [`PartWriter::finish`] gives the I/O error that stopped it.
#[derive(Debug)]
pub(super) struct SinkClosed;

/// A `.part` file open for writing, and the thread that writes it.
///
/// Dropped without [`finish`](Self::finish), the queue closes and the thread
/// still writes and flushes what it was handed, unwaited, and any error it
/// meets is lost. Every exit of a transfer goes through `finish` instead.
pub(super) struct PartWriter {
    tx: mpsc::Sender<Bytes>,
    sink: JoinHandle<std::io::Result<Option<Sha256>>>,
}

impl PartWriter {
    /// Open the part at `path`, appending to what it holds or truncating it,
    /// and start the thread that writes it. `hasher` is fed every byte handed
    /// over after it; on a resume it already holds the part's bytes on disk.
    pub(super) fn open(
        path: &Path,
        appending: bool,
        hasher: Option<Sha256>,
    ) -> Result<Self, NativeError> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(appending)
            .truncate(!appending)
            .open(path)
            .map_err(|e| NativeError::io("open", &e))?;
        Ok(Self::start(file, hasher))
    }

    /// Start the thread that writes `file`.
    fn start(file: std::fs::File, hasher: Option<Sha256>) -> Self {
        let (tx, rx) = mpsc::channel(SINK_QUEUE_CHUNKS);
        Self {
            tx,
            sink: spawn_sink(file, hasher, rx),
        }
    }

    /// Queue `bytes`, the next of the file, for the thread, in pieces of at
    /// most [`PIECE_BYTES`]. Waits while the queue is full. The pieces of two
    /// writes run at once could interleave, so each is awaited before the
    /// next. A hand-over of nothing queues nothing, and is still refused
    /// once the thread has stopped.
    pub(super) async fn write(&self, bytes: Bytes) -> Result<(), SinkClosed> {
        if self.tx.is_closed() {
            return Err(SinkClosed);
        }
        for piece in pieces(bytes) {
            self.tx.send(piece).await.map_err(|_| SinkClosed)?;
        }
        Ok(())
    }

    /// Close the queue and wait for the thread to write and flush what it
    /// was handed, mapping its two failure layers onto [`NativeError`].
    /// Returns the hasher, fed every byte handed over.
    pub(super) async fn finish(self) -> Result<Option<Sha256>, NativeError> {
        let Self { tx, sink } = self;
        drop(tx);
        match sink.await {
            Ok(Ok(hasher)) => Ok(hasher),
            Ok(Err(e)) => Err(NativeError::io("write", &e)),
            Err(e) => Err(NativeError::Io {
                operation: "write".to_string(),
                message: format!("sink thread panicked: {e}"),
            }),
        }
    }
}

/// `bytes` in order, in pieces of at most [`PIECE_BYTES`], sharing its
/// buffer rather than copying it.
fn pieces(mut bytes: Bytes) -> impl Iterator<Item = Bytes> {
    std::iter::from_fn(move || {
        if bytes.is_empty() {
            return None;
        }
        Some(bytes.split_to(bytes.len().min(PIECE_BYTES)))
    })
}

/// The sink half of the transfer: a blocking thread that owns the `.part`
/// file and the hasher, draining chunks the network loop sends it.
///
/// Returns the hasher once the channel closes and the buffer is flushed.
fn spawn_sink(
    file: std::fs::File,
    mut hasher: Option<Sha256>,
    mut rx: mpsc::Receiver<Bytes>,
) -> JoinHandle<std::io::Result<Option<Sha256>>> {
    tokio::task::spawn_blocking(move || {
        let mut writer = BufWriter::with_capacity(SINK_BUF_BYTES, file);
        while let Some(chunk) = rx.blocking_recv() {
            writer.write_all(&chunk)?;
            if let Some(h) = hasher.as_mut() {
                h.update(&chunk);
            }
        }
        writer.flush()?;
        Ok(hasher)
    })
}

#[cfg(test)]
#[path = "part_writer_tests.rs"]
mod tests;
