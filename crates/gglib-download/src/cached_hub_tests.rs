//! Tests for [`super::CachedHub`]: what reaches the Hub behind it.

use std::sync::Arc;

use gglib_core::ports::huggingface::HfClientPort;
use gglib_core::ports::huggingface::fake_hub::{FakeHub, hub_file};

use super::CachedHub;

/// The commit every file is read at.
const AT: &str = "89abcdef0123456789abcdef0123456789abcdef";

/// `len` bytes, each its offset's low byte, from `start`, at most `max`.
fn bytes(len: u64, start: u64, max: u64) -> Vec<u8> {
    #[allow(clippy::cast_possible_truncation, reason = "a test file's offsets")]
    (start..(start + max).min(len))
        .map(|offset| offset as u8)
        .collect()
}

/// A Hub of repository `o/r` holding `m.gguf`, whose head is [`bytes`] of
/// `len`.
fn hub(len: u64) -> Arc<FakeHub> {
    Arc::new(
        FakeHub::repo("o/r", vec![hub_file("m.gguf", len, "m-oid")])
            .with_head("m.gguf", &bytes(len, 0, len)),
    )
}

/// The head reads and the reads on `hub` was asked, as lengths and as
/// first bytes and lengths.
fn reads(hub: &FakeHub) -> (Vec<u64>, Vec<(u64, u64)>) {
    let heads = hub.heads_asked.lock().unwrap();
    let ranges = hub.ranges_asked.lock().unwrap();
    (
        heads.iter().map(|(_, _, _, len)| *len).collect(),
        ranges
            .iter()
            .map(|(_, _, _, start, len)| (*start, *len))
            .collect(),
    )
}

/// A repository's snapshot is asked of the Hub once, and one the Hub
/// refused is asked again.
#[tokio::test]
async fn each_repository_reaches_the_hub_once() {
    let hub = hub(0);
    let cached = CachedHub::new(hub.clone());

    for _ in 0..3 {
        cached.snapshot("o/r").await.unwrap();
    }
    for _ in 0..2 {
        cached.snapshot("o/missing").await.unwrap_err();
    }

    assert_eq!(hub.snapshots_of("o/r"), 1);
    assert_eq!(hub.snapshots_of("o/missing"), 2);
}

/// A head is read once; a shorter one is cut from it, and a longer one
/// reads on from where it ended.
#[tokio::test]
async fn a_head_is_read_once_and_read_on_from_where_it_ended() {
    let hub = hub(1_000);
    let cached = CachedHub::new(hub.clone());

    let head = cached.read_head("o/r", "m.gguf", AT, 100).await.unwrap();
    let shorter = cached.read_head("o/r", "m.gguf", AT, 10).await.unwrap();
    let longer = cached.read_head("o/r", "m.gguf", AT, 300).await.unwrap();

    assert_eq!(head, bytes(1_000, 0, 100));
    assert_eq!(shorter, bytes(1_000, 0, 10));
    assert_eq!(longer, bytes(1_000, 0, 300));
    assert_eq!(reads(&hub), (vec![100], vec![(100, 200)]));
}

/// A file shorter than a read is all read: no longer read asks again.
#[tokio::test]
async fn a_file_read_whole_is_not_read_again() {
    let hub = hub(50);
    let cached = CachedHub::new(hub.clone());

    cached.read_head("o/r", "m.gguf", AT, 100).await.unwrap();
    let again = cached.read_head("o/r", "m.gguf", AT, 1_000).await.unwrap();

    assert_eq!(again, bytes(50, 0, 50));
    assert_eq!(reads(&hub), (vec![100], vec![]));
}

/// A head that ends exactly where the file does reads on to nothing: that
/// empty read is the end of the file, and no longer read asks again.
#[tokio::test]
async fn an_empty_read_on_is_the_end_of_the_file() {
    let hub = hub(100);
    let cached = CachedHub::new(hub.clone());

    cached.read_head("o/r", "m.gguf", AT, 100).await.unwrap();
    let longer = cached.read_head("o/r", "m.gguf", AT, 300).await.unwrap();
    let again = cached.read_head("o/r", "m.gguf", AT, 1_000).await.unwrap();

    assert_eq!(longer, bytes(100, 0, 100));
    assert_eq!(again, bytes(100, 0, 100));
    assert_eq!(reads(&hub), (vec![100], vec![(100, 200)]));
}

/// A file's head read at one revision is no answer for another: each
/// revision's bytes are read of the Hub at that revision.
#[tokio::test]
async fn a_head_is_kept_for_its_revision_alone() {
    let hub = hub(1_000);
    let cached = CachedHub::new(hub.clone());

    cached.read_head("o/r", "m.gguf", AT, 100).await.unwrap();
    cached
        .read_head("o/r", "m.gguf", "main", 100)
        .await
        .unwrap();
    cached.read_head("o/r", "m.gguf", AT, 100).await.unwrap();

    let revisions: Vec<_> = hub
        .heads_asked
        .lock()
        .unwrap()
        .iter()
        .map(|(_, _, revision, _)| revision.clone())
        .collect();
    assert_eq!(revisions, [AT, "main"]);
}
