//! `/api/images/generations` on the router a daemon builds: the proxy's
//! handler over the daemon's own image driver. With nothing in the library,
//! drawing is unavailable and says why, before anything queues.
//! `/api/images/drawing` beside it says so before anything is sent. A draw
//! the image runtime failed is answered here in the runtime's own words. A
//! model that was not launched is answered as the endpoint answers it.
//!
//! That the route asks for the daemon's token is `daemon_token_door`'s
//! sweep, which walks it with every other `/api` route.

mod common;

use std::sync::Arc;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::StatusCode;
use http_body_util::BodyExt;
use tokio::sync::mpsc;
use tower::ServiceExt;

use common::harness::{test_access, test_app, test_state};
use common::origin::{HOST, authed};
use gglib_core::CorsConfig;
use gglib_core::contracts::http::images::DrawingAvailability;
use gglib_core::ports::{
    ImageBatch, ImageError, ImageGenerationPort, ImageProgress, ImageRequest, ModelRuntimeError,
};

/// What sd-server said of a file it could not use, with a path in it.
const SD_WORDS: &str = "cannot load component from '/Users/someone/models/vae.gguf'";

/// Fails every draw as the image runtime does, in [`SD_WORDS`].
#[derive(Debug)]
struct Fails;

#[async_trait]
impl ImageGenerationPort for Fails {
    async fn generate(
        &self,
        _request: ImageRequest,
        _progress: mpsc::Sender<ImageProgress>,
    ) -> Result<ImageBatch, ImageError> {
        Err(ImageError::NotLoaded {
            message: SD_WORDS.to_owned(),
        })
    }

    async fn drawing(&self, _chosen: Option<u32>) -> DrawingAvailability {
        DrawingAvailability::with("sdxl")
    }
}

/// The daemon's own door is this machine's: `gglib draw` here reads why
/// the image runtime failed a draw in the runtime's own words, the file it
/// names included, where the endpoint says only the kind of failure.
#[tokio::test]
async fn a_failed_draw_is_answered_in_the_image_runtimes_words() {
    let mut state = Arc::into_inner(test_state().await).expect("the only holder");
    state.images = Arc::new(Fails);
    let app = gglib_axum::create_router(Arc::new(state), &CorsConfig::LocalOnly, test_access());
    let response = app
        .oneshot(
            authed()
                .method("POST")
                .uri("/api/images/generations")
                .header("host", HOST)
                .header("content-type", "application/json")
                .body(Body::from(r#"{"prompt":"a lighthouse"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body: serde_json::Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(body["error"]["code"], "image_generation_failed");
    assert_eq!(
        body["error"]["message"],
        format!("the image model could not be loaded: {SD_WORDS}")
    );
}

/// Refuses every draw for an image model's missing file, by its path.
#[derive(Debug)]
struct FileGone;

#[async_trait]
impl ImageGenerationPort for FileGone {
    async fn generate(
        &self,
        _request: ImageRequest,
        _progress: mpsc::Sender<ImageProgress>,
    ) -> Result<ImageBatch, ImageError> {
        Err(ImageError::Runtime(ModelRuntimeError::ModelFileNotFound {
            model: "z-image".to_owned(),
            path: "/Users/someone/models/vae.gguf".to_owned(),
        }))
    }

    async fn drawing(&self, _chosen: Option<u32>) -> DrawingAvailability {
        DrawingAvailability::with("z-image")
    }
}

/// A runtime error is the endpoint's own mapping at this door too: a missing
/// file is answered by its model's name, and not its path.
#[tokio::test]
async fn a_missing_file_is_answered_as_the_endpoint_answers_it() {
    let mut state = Arc::into_inner(test_state().await).expect("the only holder");
    state.images = Arc::new(FileGone);
    let app = gglib_axum::create_router(Arc::new(state), &CorsConfig::LocalOnly, test_access());
    let response = app
        .oneshot(
            authed()
                .method("POST")
                .uri("/api/images/generations")
                .header("host", HOST)
                .header("content-type", "application/json")
                .body(Body::from(r#"{"prompt":"a lighthouse"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body: serde_json::Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "model_file_not_found");
    assert_eq!(
        body["error"]["message"],
        "a file of z-image is missing on the hub"
    );
}

#[tokio::test]
async fn an_empty_library_has_nothing_to_draw_with() {
    let app = test_app(CorsConfig::LocalOnly).await;
    let response = app
        .oneshot(
            authed()
                .method("POST")
                .uri("/api/images/generations")
                .header("host", HOST)
                .header("content-type", "application/json")
                .body(Body::from(r#"{"prompt":"a lighthouse"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body: serde_json::Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "drawing_unavailable");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no image model"),
        "{body}"
    );
}

async fn drawing(query: &str) -> serde_json::Value {
    let app = test_app(CorsConfig::LocalOnly).await;
    let response = app
        .oneshot(
            authed()
                .uri(format!("/api/images/drawing{query}"))
                .header("host", HOST)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

/// The Draw button's answer: with no image runtime here, unavailable and
/// why; a far chat's model is refused before anything here is asked.
#[tokio::test]
async fn the_drawing_route_says_why_drawing_is_unavailable() {
    let here = drawing("").await;
    assert_eq!(here["available"], false, "{here}");
    assert_eq!(here["code"], "drawing_unavailable");
    assert!(
        here["reason"].as_str().unwrap().contains("not installed"),
        "{here}"
    );

    let far = drawing("?far=true&calls_tools=true").await;
    assert!(
        far["reason"].as_str().unwrap().contains("another machine"),
        "{far}"
    );
}

/// A body that carries a picture is longer than axum's 2 MiB: the daemon's
/// door reads one and answers it as any request (here, with nothing to draw
/// with), and refuses one over the limit with the proxy's code.
#[tokio::test]
async fn the_route_reads_a_body_long_enough_for_a_picture() {
    let post = |megabytes: usize| async move {
        let picture = "A".repeat(megabytes * 1024 * 1024);
        let body = serde_json::json!({"prompt": "a lighthouse", "image": picture});
        test_app(CorsConfig::LocalOnly)
            .await
            .oneshot(
                authed()
                    .method("POST")
                    .uri("/api/images/generations")
                    .header("host", HOST)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap()
    };

    let read = post(6).await;
    assert_eq!(read.status(), StatusCode::BAD_REQUEST);
    let body: serde_json::Value =
        serde_json::from_slice(&read.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["error"]["code"], "drawing_unavailable", "{body}");

    let refused = post(33).await;
    assert_eq!(refused.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body: serde_json::Value =
        serde_json::from_slice(&refused.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["error"]["code"], "request_too_large", "{body}");
}
