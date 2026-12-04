//! `POST /v1/images/generations` on the real proxy: inside the bearer guard
//! like every route a credential reaches, answered by the image driver the
//! daemon hands the proxy, and refused as unavailable on a proxy with none. A
//! draw the image runtime failed is answered without the runtime's words.
//! `GET /v1/gglib/images/drawing` beside it: whether that driver can draw.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use gglib_core::ports::{
    GeneratedImage, ImageBatch, ImageError, ImageGenerationPort, ImageProgress, ImageRequest,
    ModelRuntimeError,
};
use gglib_core::{CorsConfig, DevicePorts, ProxyAccessConfig};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::sync::mpsc;

mod fixtures;

/// Draws one three-byte image, whatever it is asked.
#[derive(Debug)]
struct OneImage;

#[async_trait]
impl ImageGenerationPort for OneImage {
    async fn generate(
        &self,
        _request: ImageRequest,
        _progress: mpsc::Sender<ImageProgress>,
    ) -> Result<ImageBatch, ImageError> {
        Ok(ImageBatch {
            model: "sdxl".to_owned(),
            images: vec![GeneratedImage {
                bytes: vec![1, 2, 3],
                mime: "image/png",
                width: 1024,
                height: 1024,
            }],
            elapsed: Duration::from_secs(1),
        })
    }

    /// Its model, and as that model's id whatever was chosen.
    async fn drawing(
        &self,
        chosen: Option<u32>,
    ) -> gglib_core::contracts::http::images::DrawingAvailability {
        gglib_core::contracts::http::images::DrawingAvailability {
            model_id: chosen,
            ..gglib_core::contracts::http::images::DrawingAvailability::with("sdxl")
        }
    }
}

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

    async fn drawing(
        &self,
        _chosen: Option<u32>,
    ) -> gglib_core::contracts::http::images::DrawingAvailability {
        gglib_core::contracts::http::images::DrawingAvailability::with("sdxl")
    }
}

async fn serve(
    images: Option<Arc<dyn ImageGenerationPort>>,
) -> (String, tokio_util::sync::CancellationToken) {
    let access = ProxyAccessConfig::new(
        CorsConfig::LocalOnly,
        Some("secret123".to_owned()),
        "127.0.0.1",
        vec![],
    )
    .with_devices(DevicePorts {
        images,
        ..DevicePorts::default()
    });
    let (base, _, cancel) = fixtures::access::spawn_proxy(access).await;
    (base, cancel)
}

#[tokio::test]
async fn the_route_needs_the_token_and_draws_with_the_daemons_driver() {
    let (base, cancel) = serve(Some(Arc::new(OneImage))).await;
    let url = format!("{base}/v1/images/generations");
    let client = reqwest::Client::new();
    let refused = client
        .post(&url)
        .json(&json!({"prompt": "a cat"}))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);

    let drawn = client
        .post(&url)
        .bearer_auth("secret123")
        .json(&json!({"prompt": "a cat"}))
        .send()
        .await
        .unwrap();
    assert_eq!(drawn.status(), StatusCode::OK);
    let body: Value = drawn.json().await.unwrap();
    assert_eq!(body["data"], json!([{"b64_json": "AQID"}]));
    cancel.cancel();
}

#[tokio::test]
async fn a_proxy_with_no_driver_cannot_draw() {
    let (base, cancel) = serve(None).await;
    let response = reqwest::Client::new()
        .post(format!("{base}/v1/images/generations"))
        .bearer_auth("secret123")
        .json(&json!({"prompt": "a cat"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["error"]["code"], "drawing_unavailable");
    cancel.cancel();
}

/// The endpoint's clients can be another machine: a draw the image runtime
/// failed is answered, as a response and as a stream's last event, with the
/// kind of failure and its code, and nothing of what the runtime said.
#[tokio::test]
async fn a_failed_draw_is_answered_without_the_image_runtimes_words() {
    let (base, cancel) = serve(Some(Arc::new(Fails))).await;
    let post = |stream: bool| {
        reqwest::Client::new()
            .post(format!("{base}/v1/images/generations"))
            .bearer_auth("secret123")
            .json(&json!({"prompt": "a cat", "stream": stream}))
            .send()
    };

    let refused = post(false).await.unwrap();
    assert_eq!(refused.status(), StatusCode::BAD_GATEWAY);
    let text = refused.text().await.unwrap();
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["error"]["code"], "image_generation_failed");
    assert_eq!(
        body["error"]["message"],
        "the image model could not be loaded on the hub"
    );
    assert!(
        !text.contains("/Users") && !text.contains("cannot load"),
        "{text}"
    );

    let streamed = post(true).await.unwrap();
    assert_eq!(streamed.status(), StatusCode::OK);
    let text = streamed.text().await.unwrap();
    assert!(text.contains("event: error"), "{text}");
    assert!(text.contains("image_generation_failed"), "{text}");
    assert!(
        !text.contains("/Users") && !text.contains("cannot load"),
        "{text}"
    );
    cancel.cancel();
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

    async fn drawing(
        &self,
        _chosen: Option<u32>,
    ) -> gglib_core::contracts::http::images::DrawingAvailability {
        gglib_core::contracts::http::images::DrawingAvailability::with("z-image")
    }
}

/// An image model whose file is missing is answered, as a response and as a
/// stream's last event, with the model's name and the code, and no part of
/// the file's path.
#[tokio::test]
async fn a_missing_file_is_answered_by_its_models_name_and_not_its_path() {
    let (base, cancel) = serve(Some(Arc::new(FileGone))).await;
    let post = |stream: bool| {
        reqwest::Client::new()
            .post(format!("{base}/v1/images/generations"))
            .bearer_auth("secret123")
            .json(&json!({"prompt": "a cat", "stream": stream}))
            .send()
    };

    let refused = post(false).await.unwrap();
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    let text = refused.text().await.unwrap();
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["error"]["code"], "model_file_not_found");
    assert_eq!(
        body["error"]["message"],
        "a file of z-image is missing on the hub"
    );
    assert!(
        !text.contains("/Users") && !text.contains("vae.gguf"),
        "{text}"
    );

    let streamed = post(true).await.unwrap();
    assert_eq!(streamed.status(), StatusCode::OK);
    let text = streamed.text().await.unwrap();
    assert!(text.contains("event: error"), "{text}");
    assert!(text.contains("model_file_not_found"), "{text}");
    assert!(
        text.contains("a file of z-image is missing on the hub"),
        "{text}"
    );
    assert!(
        !text.contains("/Users") && !text.contains("vae.gguf"),
        "{text}"
    );
    cancel.cancel();
}

/// Whether a turn sent with Draw pressed can draw: behind the token, the
/// driver's model when it can, the reason when it cannot; `image_model`
/// reaches the driver as the model chosen.
#[tokio::test]
async fn the_drawing_route_says_whether_the_daemons_driver_can_draw() {
    let (base, cancel) = serve(Some(Arc::new(OneImage))).await;
    let client = reqwest::Client::new();
    let get = |query: &'static str| {
        client
            .get(format!("{base}/v1/gglib/images/drawing{query}"))
            .bearer_auth("secret123")
            .send()
    };
    let refused = client
        .get(format!("{base}/v1/gglib/images/drawing"))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);

    let can: Value = get("").await.unwrap().json().await.unwrap();
    assert_eq!(
        can,
        json!({"available": true, "model": "sdxl", "models": [], "mcp_servers": []})
    );
    let chosen: Value = get("?image_model=7").await.unwrap().json().await.unwrap();
    assert_eq!(
        chosen,
        json!({"available": true, "model": "sdxl", "model_id": 7, "models": [], "mcp_servers": []})
    );
    let no_tools: Value = get("?calls_tools=false")
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(no_tools["available"], false);
    assert_eq!(no_tools["code"], "drawing_unavailable");
    assert!(
        no_tools["reason"]
            .as_str()
            .unwrap()
            .contains("calls no tools")
    );
    cancel.cancel();

    let (base, cancel) = serve(None).await;
    let none: Value = reqwest::Client::new()
        .get(format!("{base}/v1/gglib/images/drawing"))
        .bearer_auth("secret123")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(none["available"], false);
    cancel.cancel();
}

/// A body that carries a picture is far over axum's 2 MiB: the route takes
/// one up to the limit `/v1/chat/completions` has, and refuses a longer one
/// with its code.
#[tokio::test]
async fn the_route_takes_a_body_long_enough_for_a_picture() {
    let (base, cancel) = serve(Some(Arc::new(OneImage))).await;
    let post = |megabytes: usize| {
        let picture = "A".repeat(megabytes * 1024 * 1024);
        reqwest::Client::new()
            .post(format!("{base}/v1/images/generations"))
            .bearer_auth("secret123")
            .json(&json!({"prompt": "a cat", "image": picture}))
            .send()
    };

    let drawn = post(6).await.unwrap();
    assert_eq!(drawn.status(), StatusCode::OK);

    let refused = post(33).await.unwrap();
    assert_eq!(refused.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body: Value = refused.json().await.unwrap();
    assert_eq!(body["error"]["code"], "request_too_large");
    cancel.cancel();
}
