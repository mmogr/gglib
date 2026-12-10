use super::*;

/// `len` bytes that differ from one position to the next, so bytes out of
/// order or missing show.
fn patterned(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| u8::try_from(i % 251).unwrap_or(0).wrapping_add(seed))
        .collect()
}

#[tokio::test]
async fn bytes_handed_over_in_order_land_on_disk_and_hash_to_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.gguf.part");
    // Small pieces as hyper hands them over, and one over 1 MiB that is
    // split before it is queued.
    let chunks = [
        patterned(16 * 1024, 1),
        patterned(3 * PIECE_BYTES + 5, 2),
        patterned(7, 3),
        patterned(8 * 1024, 4),
    ];

    let part = PartWriter::open(&path, false, Some(Sha256::new())).unwrap();
    for chunk in &chunks {
        part.write(Bytes::copy_from_slice(chunk)).await.unwrap();
    }
    let hasher = part.finish().await.unwrap().expect("a hasher was given");

    let file = chunks.concat();
    assert_eq!(std::fs::read(&path).unwrap(), file);
    assert_eq!(hasher.finalize(), Sha256::digest(&file));
}

#[tokio::test]
async fn an_append_with_a_seeded_hasher_gives_the_whole_files_digest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.gguf.part");
    let file = patterned(2 * PIECE_BYTES + 300, 9);
    let (on_disk, rest) = file.split_at(PIECE_BYTES / 2);
    std::fs::write(&path, on_disk).unwrap();
    let mut seeded = Sha256::new();
    seeded.update(on_disk);

    let part = PartWriter::open(&path, true, Some(seeded)).unwrap();
    part.write(Bytes::copy_from_slice(rest)).await.unwrap();
    let hasher = part.finish().await.unwrap().expect("a hasher was given");

    assert_eq!(std::fs::read(&path).unwrap(), file);
    assert_eq!(hasher.finalize(), Sha256::digest(&file));
}

#[tokio::test]
async fn finishing_part_way_leaves_exactly_the_bytes_handed_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.gguf.part");
    // A part from an earlier run, which a fresh start truncates.
    std::fs::write(&path, patterned(5000, 7)).unwrap();
    let handed = [patterned(12 * 1024, 5), patterned(PIECE_BYTES + 1, 6)];

    // The transfer stops here, as a lost connection or a cancel stops it,
    // with the rest of the file never handed over.
    let part = PartWriter::open(&path, false, None).unwrap();
    for chunk in &handed {
        part.write(Bytes::copy_from_slice(chunk)).await.unwrap();
    }
    let hasher = part.finish().await.unwrap();

    assert!(hasher.is_none(), "no hasher was given");
    assert_eq!(std::fs::read(&path).unwrap(), handed.concat());
}

#[test]
fn a_large_hand_over_is_queued_in_pieces_of_at_most_a_mib() {
    let whole = Bytes::from(patterned(8 * PIECE_BYTES + 1, 0));
    let base = whole.as_ptr();

    let split: Vec<Bytes> = pieces(whole.clone()).collect();

    assert_eq!(split.len(), 9);
    assert!(split.iter().all(|p| p.len() <= PIECE_BYTES));
    assert_eq!(
        split.concat(),
        whole.to_vec(),
        "the pieces keep their order"
    );
    for (i, piece) in split.iter().enumerate() {
        assert_eq!(
            piece.as_ptr(),
            base.wrapping_add(i * PIECE_BYTES),
            "piece {i} shares the hand-over's buffer"
        );
    }
    assert_eq!(pieces(Bytes::new()).count(), 0);
}

#[tokio::test]
async fn a_write_queues_a_large_hand_over_in_pieces_of_at_most_a_mib() {
    // The queue's other end is read here, in place of the thread.
    let (tx, mut rx) = mpsc::channel(SINK_QUEUE_CHUNKS);
    let part = PartWriter {
        tx,
        sink: tokio::spawn(async { Ok(None) }),
    };
    let whole = Bytes::from(patterned(3 * PIECE_BYTES + 5, 0));

    part.write(whole.clone()).await.unwrap();
    drop(part);
    let mut queued = Vec::new();
    while let Some(piece) = rx.recv().await {
        queued.push(piece);
    }

    assert_eq!(
        queued.iter().map(Bytes::len).collect::<Vec<_>>(),
        [PIECE_BYTES, PIECE_BYTES, PIECE_BYTES, 5]
    );
    assert_eq!(queued.concat(), whole.to_vec());
}

#[tokio::test]
async fn a_write_error_on_the_thread_surfaces_from_finish_as_io() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.gguf.part");
    std::fs::write(&path, b"").unwrap();
    // Opened for reading only: every write to it fails, on every OS.
    let read_only = std::fs::File::open(&path).unwrap();

    let part = PartWriter::start(read_only, Some(Sha256::new()));
    part.write(Bytes::from_static(b"a few bytes"))
        .await
        .expect("the thread is still taking bytes");
    let finished = part.finish().await;

    assert!(
        matches!(&finished, Err(NativeError::Io { operation, .. }) if operation == "write"),
        "got {finished:?}"
    );
}

#[tokio::test]
async fn a_write_after_the_thread_died_is_refused_and_finish_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.gguf.part");
    std::fs::write(&path, b"").unwrap();
    let read_only = std::fs::File::open(&path).unwrap();

    // The thread fails once its 4 MiB buffer fills, and the queue holds 32
    // pieces, so it is dead well before 100 MiB are handed over.
    let part = PartWriter::start(read_only, None);
    let piece = Bytes::from(vec![0u8; PIECE_BYTES]);
    let mut refused = false;
    for _ in 0..100 {
        if part.write(piece.clone()).await.is_err() {
            refused = true;
            break;
        }
    }
    // A hand-over of nothing is refused too: there is no piece whose send
    // would fail.
    let empty_refused = part.write(Bytes::new()).await.is_err();
    let finished = part.finish().await;

    assert!(refused, "a dead thread's writer kept taking bytes");
    assert!(
        empty_refused,
        "a dead thread's writer took an empty hand-over"
    );
    assert!(
        matches!(&finished, Err(NativeError::Io { operation, .. }) if operation == "write"),
        "got {finished:?}"
    );
}
