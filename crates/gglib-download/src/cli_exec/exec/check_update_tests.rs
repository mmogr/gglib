//! `check_update_with` against a Hub that holds one repository at a
//! commit.

use super::*;
use gglib_core::ports::huggingface::fake_hub::FakeHub;

const REPO: &str = "owner/repo";
const RECORDED: &str = "1111111111111111111111111111111111111111";
const NEWER: &str = "2222222222222222222222222222222222222222";

/// A Hub holding [`REPO`] at commit `sha`. Any other repo is not found.
fn hub(sha: &str) -> FakeHub {
    let mut hub = FakeHub::repo(REPO, Vec::new());
    hub.repo_mut(REPO).commit = sha.to_owned();
    hub
}

#[tokio::test]
async fn a_hub_that_names_the_recorded_sha_is_not_an_update() {
    let hub = hub(RECORDED);

    let check = check_update_with(&hub, REPO, Some(RECORDED)).await.unwrap();

    assert!(!check.has_update);
    assert_eq!(check.current_sha.as_deref(), Some(RECORDED));
    assert_eq!(check.latest_sha, RECORDED);
}

#[tokio::test]
async fn a_hub_past_the_recorded_sha_is_an_update() {
    let hub = hub(NEWER);

    let check = check_update_with(&hub, REPO, Some(RECORDED)).await.unwrap();

    assert!(check.has_update);
    assert_eq!(check.current_sha.as_deref(), Some(RECORDED));
    assert_eq!(check.latest_sha, NEWER);
}

#[tokio::test]
async fn a_model_with_no_recorded_sha_is_an_update() {
    let hub = hub(NEWER);

    let check = check_update_with(&hub, REPO, None).await.unwrap();

    assert!(check.has_update);
    assert_eq!(check.current_sha, None);
    assert_eq!(check.latest_sha, NEWER);
}

#[tokio::test]
async fn a_repository_the_hub_does_not_hold_fails_the_check() {
    let error = check_update_with(&FakeHub::default(), REPO, Some(RECORDED))
        .await
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "Failed to get repo info: Model not found: owner/repo"
    );
}
