//! Tests for [`download_group`] and [`largest_projector`].

use super::*;
use crate::ports::huggingface::HfPortError;
use crate::ports::huggingface::fake_hub::{FakeHub, RoleParser, commit_of, hub_file};

/// The snapshot `hub` holds of `o/r`, taken without a request.
fn held(hub: &FakeHub) -> RepoSnapshot {
    hub.repos
        .iter()
        .find(|repo| repo.model_id() == "o/r")
        .cloned()
        .unwrap()
}

fn paths(group: &DownloadGroup) -> Vec<&str> {
    group.files().map(|f| f.path.as_str()).collect()
}

/// The projector is the largest file whose head says it is one, whatever
/// its name says.
#[tokio::test]
async fn the_group_is_the_weights_then_the_largest_projector() {
    let hub = FakeHub::repo(
        "o/r",
        vec![
            hub_file("m-Q8_0-00001-of-00002.gguf", 10, "w1"),
            hub_file("m-Q8_0-00002-of-00002.gguf", 5, "w2"),
        ],
    )
    .with_projector("o/r", hub_file("mmproj-F16.gguf", 2, "pf"))
    .with_projector("o/r", hub_file("vision-BF16.gguf", 3, "pb"));

    let group = download_group(&hub, &RoleParser, &held(&hub), "Q8_0")
        .await
        .unwrap();

    assert_eq!(
        paths(&group),
        [
            "m-Q8_0-00001-of-00002.gguf",
            "m-Q8_0-00002-of-00002.gguf",
            "vision-BF16.gguf"
        ]
    );
    let projector = group.projector.expect("the largest projector");
    assert_eq!(projector.sha256.as_deref(), Some("pb"));
}

/// A file named as a projector whose head says weights is not fetched as
/// one.
#[tokio::test]
async fn a_file_named_as_a_projector_is_one_only_if_its_head_says_so() {
    let hub = FakeHub::repo(
        "o/r",
        vec![
            hub_file("m-Q8_0.gguf", 10, "w"),
            hub_file("mmproj-lookalike.gguf", 50, "l"),
        ],
    )
    .with_head("mmproj-lookalike.gguf", b"weights");

    let group = download_group(&hub, &RoleParser, &held(&hub), "Q8_0")
        .await
        .unwrap();

    assert!(group.projector.is_none());
}

#[tokio::test]
async fn a_repository_without_projectors_gives_the_weights_alone() {
    let hub = FakeHub::repo("o/r", vec![hub_file("m-Q8_0.gguf", 10, "w")]);

    let group = download_group(&hub, &RoleParser, &held(&hub), "Q8_0")
        .await
        .unwrap();

    assert_eq!(paths(&group), ["m-Q8_0.gguf"]);
    assert!(group.projector.is_none());
}

/// A group is read from the snapshot it is given: the Hub is asked for
/// nothing but the heads that say which file is the projector, and the
/// projector comes with its SHA-256.
#[tokio::test]
async fn a_group_asks_the_hub_for_heads_alone_at_the_snapshots_commit() {
    let hub = FakeHub::repo("o/r", vec![hub_file("m-Q8_0.gguf", 10, "w")])
        .with_projector("o/r", hub_file("mmproj-F16.gguf", 2, "pf"));

    let group = download_group(&hub, &RoleParser, &held(&hub), "Q8_0")
        .await
        .unwrap();

    assert_eq!(paths(&group), ["m-Q8_0.gguf", "mmproj-F16.gguf"]);
    assert_eq!(
        group.projector.and_then(|p| p.sha256).as_deref(),
        Some("pf")
    );
    assert_eq!(hub.snapshots_of("o/r"), 0);
    let revisions: Vec<_> = hub
        .heads_asked
        .lock()
        .unwrap()
        .iter()
        .map(|(_, _, revision, _)| revision.clone())
        .collect();
    assert_eq!(
        revisions,
        [commit_of("o/r"), commit_of("o/r")],
        "each head is read at the snapshot's commit"
    );
}

/// Projectors alone are not a download: the missing variant is the answer,
/// not a group of one projector.
#[tokio::test]
async fn a_variant_the_repository_lacks_is_not_found() {
    let hub = FakeHub::default().with_projector("o/r", hub_file("mmproj-F16.gguf", 2, "pf"));

    let refused = download_group(&hub, &RoleParser, &held(&hub), "Q8_0").await;

    assert!(matches!(
        refused,
        Err(HfPortError::QuantizationNotFound { .. })
    ));
}

fn variant(label: &str, role: GgufFileRole, total_size: u64) -> HfQuantInfo {
    HfQuantInfo {
        label: label.to_owned(),
        role: Some(role),
        file_paths: vec![format!("{label}.gguf")],
        total_size,
    }
}

#[test]
fn the_largest_projector_is_taken_the_first_by_label_of_a_tie() {
    let variants = [
        variant("Q8_0", GgufFileRole::Weights, 900),
        variant("mmproj-F16", GgufFileRole::Projector, 600),
        variant("mmproj-BF16", GgufFileRole::Projector, 600),
        variant("mmproj-Q8_0", GgufFileRole::Projector, 300),
        variant("mtp", GgufFileRole::Sidecar, 800),
    ];

    let largest = largest_projector(&variants).unwrap();

    assert_eq!(largest.label, "mmproj-BF16");
    assert!(largest_projector(&variants[..1]).is_none());
}
