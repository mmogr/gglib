//! Tests for a file check's verdict: each mix of file healths gives one
//! verdict, read in one word.

use super::tests::{WEIGHTS, fixture, row, sha256};
use crate::domain::ModelFile;
use crate::ports::huggingface::fake_hub::FakeHub;
use crate::services::{OverallHealth, ShardHealth, VerificationReport, damaged_line};

fn corrupt() -> ShardHealth {
    ShardHealth::Corrupt {
        expected: "a".repeat(64),
        actual: "b".repeat(64),
    }
}

/// The verdict on `files` and its word.
fn verdict(files: &[ShardHealth]) -> (OverallHealth, &'static str) {
    let overall = OverallHealth::of(files);
    (overall.clone(), overall.word())
}

#[test]
fn every_file_matching_is_healthy() {
    assert_eq!(
        verdict(&[ShardHealth::Healthy, ShardHealth::Healthy]),
        (OverallHealth::Healthy, "Healthy")
    );
}

#[test]
fn a_corrupt_or_missing_file_is_unhealthy_whatever_else_there_is() {
    for files in [
        vec![ShardHealth::Healthy, corrupt()],
        vec![ShardHealth::Missing, ShardHealth::Healthy],
        vec![ShardHealth::Healthy, ShardHealth::Missing],
        vec![corrupt(), ShardHealth::Healthy],
    ] {
        assert_eq!(
            verdict(&files),
            (OverallHealth::Unhealthy, "Unhealthy"),
            "{files:?}"
        );
    }
}

#[test]
fn each_file_health_reads_as_its_word() {
    let words: Vec<_> = ShardHealth::all().iter().map(ShardHealth::word).collect();
    assert_eq!(words, ["Healthy", "Corrupt", "Missing"]);
    assert_eq!(corrupt().word(), "Corrupt");
}

#[test]
fn the_damaged_line_counts_its_files() {
    assert_eq!(damaged_line(0), None);
    assert_eq!(damaged_line(1).as_deref(), Some("1 file damaged"));
    assert_eq!(damaged_line(2).as_deref(), Some("2 files damaged"));
    assert_eq!(damaged_line(12).as_deref(), Some("12 files damaged"));
}

async fn report(dir: &std::path::Path, rows: Vec<ModelFile>) -> VerificationReport {
    let f = fixture(dir, rows, FakeHub::default());
    let (mut progress, verifying) = f.service.verify_model_integrity(1).await.unwrap();
    while progress.recv().await.is_some() {}
    verifying.await.unwrap().unwrap()
}

/// A file not on disk beside one that matched: the report says how many are
/// damaged, and a clean check says nothing of damage.
#[tokio::test]
async fn a_report_says_how_many_files_are_damaged() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(WEIGHTS), "weights").unwrap();
    let damaged = report(
        dir.path(),
        vec![
            row(0, WEIGHTS, &sha256("weights")),
            row(1, "zeta-extra.gguf", &sha256("extra")),
        ],
    )
    .await;
    assert_eq!(damaged.damage.as_deref(), Some("1 file damaged"));

    let clean = report(dir.path(), vec![row(0, WEIGHTS, &sha256("weights"))]).await;
    assert_eq!(clean.damage, None);
}
