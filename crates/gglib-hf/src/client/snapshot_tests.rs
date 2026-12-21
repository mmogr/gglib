//! Tests for the snapshot request: what is asked, and how a refusal names
//! the repository.

use gglib_core::ports::huggingface::{HfClientPort, HfPortError};
use serde_json::json;

use super::super::HfClient;
use crate::client::tests::test_config;
use crate::http::testing::{CannedResponse, FakeBackend};

/// A repository is asked for once, at its model info with `blobs=true`.
#[tokio::test]
async fn a_snapshot_is_one_request_with_blobs() {
    let backend = FakeBackend::new().with_response(
        "models/o/X-GGUF",
        CannedResponse::of(json!({
            "id": "o/X-GGUF",
            "sha": "c1",
            "siblings": [{"rfilename": "X-Q8_0.gguf", "size": 8}],
        })),
    );
    let client = HfClient::with_backend(test_config(), backend);

    let snapshot = HfClientPort::snapshot(&client, "o/X-GGUF").await.unwrap();

    assert_eq!(snapshot.commit, "c1");
    assert_eq!(
        client.backend.got(),
        ["https://huggingface.co/api/models/o/X-GGUF?blobs=true"]
    );
}

/// A repository the Hub does not have, and one it will not show, are
/// named by owner and name, without the request's query.
#[tokio::test]
async fn a_refused_snapshot_names_the_repository_without_the_query() {
    let missing = HfClient::with_backend(test_config(), FakeBackend::new());
    let hidden = HfClient::with_backend(
        test_config(),
        FakeBackend::new()
            .with_status("models/o/gated", 401)
            .with_status("models/o/forbidden", 403),
    );

    let not_found = HfClientPort::snapshot(&missing, "o/nothing").await;
    let gated = HfClientPort::snapshot(&hidden, "o/gated").await;
    let forbidden = HfClientPort::snapshot(&hidden, "o/forbidden").await;

    assert!(
        matches!(&not_found, Err(HfPortError::ModelNotFound { model_id }) if model_id == "o/nothing"),
        "{not_found:?}"
    );
    for (refused, repo) in [(gated, "o/gated"), (forbidden, "o/forbidden")] {
        assert!(
            matches!(&refused, Err(HfPortError::AuthRequired { model_id }) if model_id == repo),
            "{refused:?}"
        );
    }
}
