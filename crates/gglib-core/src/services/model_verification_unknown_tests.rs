//! Tests for the repair of a model whose every file is a damaged shard of
//! its weights, as its records say.

use super::tests::{REPO, fixture, row, sha256};
use crate::ports::huggingface::fake_hub::{FakeHub, hub_file};

/// Both shards of a variant, recorded as its weights and damaged, are
/// repaired, each fetched again.
#[tokio::test]
async fn damaged_shards_the_download_fetches_are_repaired() {
    let (first, second) = (
        "zeta.Q8_0-00001-of-00002.gguf",
        "zeta.Q8_0-00002-of-00002.gguf",
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(first), "damaged").unwrap();
    std::fs::write(dir.path().join(second), "damaged").unwrap();
    let rows = vec![
        row(0, first, &sha256("weights")),
        row(1, second, &sha256("weights")),
    ];
    let hub = FakeHub::repo(
        REPO,
        vec![hub_file(first, 7, "a-oid"), hub_file(second, 7, "b-oid")],
    );
    let f = fixture(dir.path(), rows, hub);

    let started = f.service.repair_model(1, None).await.unwrap();

    assert_eq!(started.files, [first, second]);
    assert!(!dir.path().join(second).exists());
}
