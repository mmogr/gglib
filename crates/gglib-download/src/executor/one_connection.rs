//! A pass over one connection: its answer's body handed to the writer as
//! it arrives.

use reqwest::Response;

use super::feed::{Feed, cancelled, next_bytes};
use super::native::{NativeDownload, NativeError};

/// Hand `response`'s body to `feed` as it arrives, to its end.
///
/// Only the wait on the socket is timed: a hand-over to the writer that
/// waits is a slow disk, not a quiet connection.
pub(super) async fn feed(
    mut response: Response,
    req: &NativeDownload<'_>,
    feed: &mut Feed<'_>,
) -> Result<(), NativeError> {
    loop {
        let piece = tokio::select! {
            biased;
            () = cancelled(req) => return Err(NativeError::Cancelled),
            piece = next_bytes(&mut response, req.stall_after) => piece?,
        };
        let Some(piece) = piece else {
            return Ok(());
        };
        feed.arrived(piece.len() as u64);
        if feed.write(piece).await.is_err() {
            // The sink died; finishing the writer gives the real I/O error.
            return Ok(());
        }
        feed.tick();
    }
}
