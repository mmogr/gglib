//! Integration tests for the Axum web server.
//!
//! These tests verify that routes are correctly wired to handlers.

mod common;

use axum::body::Body;
use axum::http::StatusCode;
use http_body_util::BodyExt;
use tower::ServiceExt;

use std::sync::Arc;

use common::harness::{test_access, test_app, test_state};
use common::origin::authed;
use common::ports::TEST_MODEL_PORT;
use gglib_core::CorsConfig;

#[tokio::test]
async fn health_endpoint_returns_ok() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value =
        serde_json::from_slice(&body).expect("health response is valid JSON");
    assert_eq!(json["service"], "gglib-daemon");
    assert_eq!(json["status"], "ok");
}

/// The build answer carries the machine the daemon runs on, which every
/// page names it by.
#[tokio::test]
async fn version_endpoint_says_what_machine_it_runs_on() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/version")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value =
        serde_json::from_slice(&body).expect("version response is valid JSON");
    assert_eq!(
        json["host"],
        serde_json::to_value(gglib_core::host::Host::current()).unwrap()
    );
}

#[tokio::test]
async fn models_endpoint_returns_json() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/models")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    // Verify it returns valid JSON array (may contain models in test environment)
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let body_str = std::str::from_utf8(&body).unwrap();
    assert!(
        body_str.starts_with('[') && body_str.ends_with(']'),
        "Expected JSON array, got: {body_str}"
    );
}

#[tokio::test]
async fn servers_endpoint_returns_json_array() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/servers")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], b"[]");
}

#[tokio::test]
async fn downloads_endpoint_returns_queue_snapshot() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/models/downloads/queue")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    // An idle queue snapshot: its lists and limits, and no `active` key.
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["revision"].as_u64().is_some_and(|n| n > 0), "{json}");
    assert_eq!(json["waiting"], serde_json::json!([]));
    assert_eq!(json["finished"], serde_json::json!([]));
    assert_eq!(json["full"], false);
    assert!(json["max_size"].is_u64(), "{json}");
    assert!(json.get("active").is_none(), "{json}");
    let snapshot: gglib_core::download::QueueSnapshot = serde_json::from_value(json).unwrap();
    assert!(snapshot.is_idle());
}

#[tokio::test]
async fn events_endpoint_returns_sse_stream() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/events")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // SSE endpoint should return 200 with text/event-stream content type
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get("content-type")
            .is_some_and(|v| v.to_str().unwrap_or("").starts_with("text/event-stream"))
    );
}

/// Regression test: SSE endpoint should NOT be intercepted by SPA fallback.
/// This catches the bug where /api/events returns HTML instead of event-stream.
#[tokio::test]
async fn events_endpoint_not_intercepted_by_spa_fallback() {
    use gglib_axum::create_spa_router;
    use std::io::Write;
    use tempfile::TempDir;

    let state = test_state().await;

    // Create a temp directory with an index.html (SPA fallback target)
    let temp_dir = TempDir::new().unwrap();
    let index_path = temp_dir.path().join("index.html");
    let mut file = std::fs::File::create(&index_path).unwrap();
    write!(file, "<!DOCTYPE html><html><body>SPA</body></html>").unwrap();

    // Use create_spa_router which includes the SPA fallback
    let app = create_spa_router(
        Arc::clone(&state),
        temp_dir.path(),
        &CorsConfig::AllowAll,
        test_access(),
    );

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/events")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // SSE endpoint should return 200 with text/event-stream, NOT HTML
    assert_eq!(response.status(), StatusCode::OK);

    let content_type = response
        .headers()
        .get("content-type")
        .map_or("", |v| v.to_str().unwrap_or(""));

    assert!(
        content_type.starts_with("text/event-stream"),
        "SSE endpoint should return text/event-stream, not HTML. Got: {content_type}"
    );

    // Double-check: should NOT be HTML
    assert!(
        !content_type.contains("text/html"),
        "SSE endpoint was intercepted by SPA fallback (returned HTML)"
    );
}

#[tokio::test]
async fn nonexistent_route_returns_not_found() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/nonexistent")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn spa_fallback_returns_index_html() {
    use gglib_axum::create_spa_router;
    use std::io::Write;
    use tempfile::TempDir;

    let state = test_state().await;

    // Create a temp directory with an index.html
    let temp_dir = TempDir::new().unwrap();
    let index_path = temp_dir.path().join("index.html");
    let mut file = std::fs::File::create(&index_path).unwrap();
    write!(file, "<!DOCTYPE html><html><body>SPA</body></html>").unwrap();

    let app = create_spa_router(
        Arc::clone(&state),
        temp_dir.path(),
        &CorsConfig::AllowAll,
        test_access(),
    );

    // Request a non-existent client-side route (not under /api/)
    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/some/client/route")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Should return 200 with text/html from index.html
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get("content-type")
            .is_some_and(|v| v.to_str().unwrap_or("").contains("text/html"))
    );

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let body_str = std::str::from_utf8(&body).unwrap();
    assert!(body_str.contains("SPA"));
}

#[tokio::test]
async fn hf_search_endpoint_accepts_post_and_returns_valid_response() {
    let app = test_app(CorsConfig::AllowAll).await;

    // Minimal valid request body for HF search
    let request_body = r#"{"query": "test", "page": 1}"#;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri(gglib_core::contracts::http::hf::SEARCH_PATH)
                .header("content-type", "application/json")
                .body(Body::from(request_body))
                .unwrap(),
        )
        .await
        .unwrap();

    // Should NOT return 404 (route not found) or 405 (method not allowed)
    // May return 200 (success) or 400/500 (validation/network error)
    assert_ne!(
        response.status(),
        StatusCode::NOT_FOUND,
        "HF search route should exist"
    );
    assert_ne!(
        response.status(),
        StatusCode::METHOD_NOT_ALLOWED,
        "HF search should accept POST method"
    );
}

// ============================================================================
// Settings API Tests (PR1 fixes - PUT alongside PATCH)
// ============================================================================

#[tokio::test]
async fn settings_endpoint_accepts_get() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/config/settings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Should return settings JSON
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn settings_endpoint_accepts_put() {
    let app = test_app(CorsConfig::AllowAll).await;

    // Empty update request (no changes)
    let request_body = r"{}";

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("PUT")
                .uri("/api/config/settings")
                .header("content-type", "application/json")
                .body(Body::from(request_body))
                .unwrap(),
        )
        .await
        .unwrap();

    // Should NOT return 405 Method Not Allowed
    assert_ne!(
        response.status(),
        StatusCode::METHOD_NOT_ALLOWED,
        "Settings should accept PUT method (frontend sends PUT)"
    );
}

#[tokio::test]
async fn settings_endpoint_accepts_patch() {
    let app = test_app(CorsConfig::AllowAll).await;

    // Empty update request (no changes)
    let request_body = r"{}";

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("PATCH")
                .uri("/api/config/settings")
                .header("content-type", "application/json")
                .body(Body::from(request_body))
                .unwrap(),
        )
        .await
        .unwrap();

    // Should NOT return 405 Method Not Allowed
    assert_ne!(
        response.status(),
        StatusCode::METHOD_NOT_ALLOWED,
        "Settings should also accept PATCH method (REST standard)"
    );
}

// ============================================================================
// Servers API Tests (PR1 fixes - collection routes with body)
// ============================================================================

#[tokio::test]
async fn servers_start_collection_route_accepts_post() {
    let app = test_app(CorsConfig::AllowAll).await;

    // Request with id in body (matches frontend transport contract)
    let request_body = format!(r#"{{"id": 999, "port": {TEST_MODEL_PORT}}}"#);

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/servers/start")
                .header("content-type", "application/json")
                .body(Body::from(request_body))
                .unwrap(),
        )
        .await
        .unwrap();

    // Contract validation: route accepts POST and returns JSON
    assert_ne!(
        response.status(),
        StatusCode::METHOD_NOT_ALLOWED,
        "POST should be allowed on /api/servers/start"
    );

    // Verify JSON response (content-type header)
    assert!(
        response
            .headers()
            .get("content-type")
            .is_some_and(|v| v.to_str().unwrap_or("").starts_with("application/json")),
        "Should return application/json content-type"
    );
}

#[tokio::test]
async fn servers_stop_collection_route_accepts_post() {
    let app = test_app(CorsConfig::AllowAll).await;

    // Request with model_id in body (matches frontend transport contract)
    let request_body = r#"{"model_id": 999}"#;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/servers/stop")
                .header("content-type", "application/json")
                .body(Body::from(request_body))
                .unwrap(),
        )
        .await
        .unwrap();

    // Contract validation: route accepts POST and returns JSON
    assert_ne!(
        response.status(),
        StatusCode::METHOD_NOT_ALLOWED,
        "POST should be allowed on /api/servers/stop"
    );

    // Verify JSON response (content-type header)
    assert!(
        response
            .headers()
            .get("content-type")
            .is_some_and(|v| v.to_str().unwrap_or("").starts_with("application/json")),
        "Should return application/json content-type"
    );
}

// ============================================================================
// Proxy API Tests - real lifecycle integration
// ============================================================================

#[tokio::test]
async fn proxy_status_returns_stopped_when_not_running() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/proxy/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Contract: 200 OK with JSON
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get("content-type")
            .is_some_and(|v| v.to_str().unwrap_or("").starts_with("application/json")),
        "Should return application/json content-type"
    );

    // Proxy not running initially, running == false
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let body_str = std::str::from_utf8(&body).unwrap();
    assert!(
        body_str.contains("\"running\":false"),
        "Proxy should report running:false when stopped, got: {body_str}"
    );
}

#[tokio::test]
async fn proxy_start_accepts_json_config() {
    let app = test_app(CorsConfig::AllowAll).await;

    let request_body = r"null";

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/proxy/start")
                .header("content-type", "application/json")
                .body(Body::from(request_body))
                .unwrap(),
        )
        .await
        .unwrap();

    // Contract: returns status code (200 or error) with JSON response
    // Note: may fail if llama-server not installed, but should not panic
    assert!(
        response
            .headers()
            .get("content-type")
            .is_some_and(|v| v.to_str().unwrap_or("").starts_with("application/json")),
        "Should return application/json content-type"
    );
}

#[tokio::test]
async fn proxy_stop_is_idempotent() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/proxy/stop")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Contract: idempotent - returns 200 even if already stopped
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get("content-type")
            .is_some_and(|v| v.to_str().unwrap_or("").starts_with("application/json")),
        "Should return application/json content-type"
    );
}

// ============================================================================
// Downloads Queue GET Test (PR1 - already fixed locally)
// ============================================================================

#[tokio::test]
async fn downloads_queue_accepts_get() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/models/downloads/queue")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    // An idle queue snapshot: its lists and limits, and no `active` key.
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["revision"].as_u64().is_some_and(|n| n > 0), "{json}");
    assert_eq!(json["waiting"], serde_json::json!([]));
    assert_eq!(json["finished"], serde_json::json!([]));
    assert_eq!(json["full"], false);
    assert!(json["max_size"].is_u64(), "{json}");
    assert!(json.get("active").is_none(), "{json}");
    let snapshot: gglib_core::download::QueueSnapshot = serde_json::from_value(json).unwrap();
    assert!(snapshot.is_idle());
}

// ============================================================================
// Parameterized Route SPA-Guard Tests (PR3 - #249, #252)
// ============================================================================
// These tests ensure parameterized routes are properly matched and not
// intercepted by SPA fallback (which would return HTML instead of JSON).
// Regression guard for Axum 0.7 `:id` vs 0.8 `{id}` syntax mismatch.

#[tokio::test]
async fn model_get_by_id_returns_json_not_html() {
    use gglib_axum::create_spa_router;
    use std::io::Write;
    use tempfile::TempDir;

    let state = test_state().await;

    // Create a temp directory with an index.html (SPA fallback target)
    let temp_dir = TempDir::new().unwrap();
    let index_path = temp_dir.path().join("index.html");
    let mut file = std::fs::File::create(&index_path).unwrap();
    write!(file, "<!DOCTYPE html><html><body>SPA</body></html>").unwrap();

    let app = create_spa_router(
        Arc::clone(&state),
        temp_dir.path(),
        &CorsConfig::AllowAll,
        test_access(),
    );

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/models/test-model-id")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Should return JSON, not be intercepted by SPA fallback
    let content_type = response
        .headers()
        .get("content-type")
        .map_or("", |v| v.to_str().unwrap_or(""));

    assert!(
        !content_type.contains("text/html"),
        "Model GET /{{id}} was intercepted by SPA fallback (returned HTML). \
         Check route param syntax ('{{{{id}}}}' for Axum 0.8)"
    );
}

#[tokio::test]
async fn model_tags_by_id_returns_json_not_html() {
    use gglib_axum::create_spa_router;
    use std::io::Write;
    use tempfile::TempDir;

    let state = test_state().await;

    let temp_dir = TempDir::new().unwrap();
    let index_path = temp_dir.path().join("index.html");
    let mut file = std::fs::File::create(&index_path).unwrap();
    write!(file, "<!DOCTYPE html><html><body>SPA</body></html>").unwrap();

    let app = create_spa_router(
        Arc::clone(&state),
        temp_dir.path(),
        &CorsConfig::AllowAll,
        test_access(),
    );

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/models/test-model-id/tags")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let content_type = response
        .headers()
        .get("content-type")
        .map_or("", |v| v.to_str().unwrap_or(""));

    assert!(
        !content_type.contains("text/html"),
        "Model tags /{{id}}/tags was intercepted by SPA fallback (returned HTML). \
         Check route param syntax ('{{{{id}}}}' for Axum 0.8)"
    );
}

#[tokio::test]
async fn a_path_param_route_returns_json_not_html() {
    use gglib_axum::create_spa_router;
    use std::io::Write;
    use tempfile::TempDir;

    let state = test_state().await;

    let temp_dir = TempDir::new().unwrap();
    let index_path = temp_dir.path().join("index.html");
    let mut file = std::fs::File::create(&index_path).unwrap();
    write!(file, "<!DOCTYPE html><html><body>SPA</body></html>").unwrap();

    let app = create_spa_router(
        Arc::clone(&state),
        temp_dir.path(),
        &CorsConfig::AllowAll,
        test_access(),
    );

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/servers/1/logs")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let content_type = response
        .headers()
        .get("content-type")
        .map_or("", |v| v.to_str().unwrap_or(""));

    assert!(
        !content_type.contains("text/html"),
        "a /{{id}}/ API route was intercepted by the SPA fallback (returned HTML). \
         Check route param syntax ('{{{{id}}}}' for Axum 0.8)"
    );
}

// ============================================================================
// Model Tags POST Body Test (PR4 - new bug found in UAT)
// ============================================================================

#[tokio::test]
async fn model_tags_accepts_post_with_body() {
    let app = test_app(CorsConfig::AllowAll).await;

    // Frontend POSTs to /api/models/{id}/tags with { tag: "..." } in body
    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/models/1/tags")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"tag":"test-tag"}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    // Should NOT return 405 Method Not Allowed
    assert_ne!(
        response.status(),
        StatusCode::METHOD_NOT_ALLOWED,
        "POST /api/models/{{id}}/tags should be allowed (frontend sends tag in body)"
    );
}

/// Proxy start should use the settings `default_context_size` when the frontend
/// sends no explicit override (body is `null`).
#[tokio::test]
async fn proxy_start_uses_settings_default_context_when_not_overridden() {
    let app = test_app(CorsConfig::AllowAll).await;

    // First, set a non-default context size in settings (8192 instead of 4096)
    let settings_response = app
        .clone()
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("PUT")
                .uri("/api/config/settings")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"default_context_size": 8192}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(
        settings_response.status(),
        StatusCode::OK,
        "PUT /api/config/settings should return 200"
    );

    // Now start the proxy with no explicit config (null body)
    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/proxy/start")
                .header("content-type", "application/json")
                .body(Body::from(r"null"))
                .unwrap(),
        )
        .await
        .unwrap();

    // Should NOT return 400 — the settings default should be used
    assert_ne!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "POST /api/proxy/start with null body should not return 400 when settings have default_context_size"
    );
}

/// Proxy start must accept a request that configures no context at all.
///
/// It used to be named for falling back to the hard-coded 4096, which is what
/// it did until #925: `to_runtime_config` now collapses that rung to `None`
/// so the launch is sized by the daemon instead. What this asserts is only
/// that the request stays valid; `wire_tests.rs` is where the resolved value
/// itself is checked.
#[tokio::test]
async fn proxy_start_accepts_a_request_that_configures_no_context() {
    let app = test_app(CorsConfig::AllowAll).await;

    // Clear any settings default by explicitly setting null
    let settings_response = app
        .clone()
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("PUT")
                .uri("/api/config/settings")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"default_context_size": null}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(
        settings_response.status(),
        StatusCode::OK,
        "PUT /api/config/settings should return 200"
    );

    // Start the proxy with an empty config object (no default_context field)
    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/proxy/start")
                .header("content-type", "application/json")
                .body(Body::from(r"{}"))
                .unwrap(),
        )
        .await
        .unwrap();

    // Should NOT return 400 — an unconfigured context is a valid request, and
    // resolves to `None` so the daemon sizes the launch.
    assert_ne!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "POST /api/proxy/start with empty body should not return 400 when nothing configures the context"
    );
}

/// The pinned-start route must run the serve cascade server-side: a full-shape
/// body with a stale model id proves the route is wired, both nested bodies
/// deserialize (camelCase options + `snake_case` proxy), and resolution fails as
/// a 404 — the GUI's stale-list race — rather than a serde 400/422.
#[tokio::test]
async fn proxy_start_pinned_resolves_the_model_or_404s() {
    let app = test_app(CorsConfig::AllowAll).await;

    let request_body = serde_json::json!({
        "model_id": 999_999,
        "options": {
            "contextLength": 4096,
            "jinja": true,
            "mtpDraftNMax": 2,
            "mtpDraftPMin": 0.75,
            "inferenceParams": { "temperature": 0.4, "minP": 0.05, "presencePenalty": 1.1 },
            "mlock": true
        },
        "proxy": {
            "port": 0,
            "cache": true,
            "cache_disk_gb": 5,
            "api_key": "test-key",
            "allowed_hosts": ["example.test"]
        }
    });

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/proxy/start-pinned")
                .header("content-type", "application/json")
                .body(Body::from(request_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "a stale model id must 404 after deserialization succeeded"
    );
}

/// A minimal pinned-start body must also deserialize — every field except
/// `model_id` is optional, mirroring `Partial<ProxyConfig>` on the GUI side.
#[tokio::test]
async fn proxy_start_pinned_accepts_a_minimal_body() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/proxy/start-pinned")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"model_id": 999999}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

/// The retag route is wired and accepts its body; an unknown id 404s after
/// deserialization (the GUI's stale-list race, not a serde 400).
#[tokio::test]
async fn model_retag_is_wired_and_404s_on_unknown_id() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/models/999999/retag")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"full": true}"#))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

/// Same contract for the update check and the upgrade.
#[tokio::test]
async fn model_upgrade_routes_are_wired_and_404_on_unknown_id() {
    let app = test_app(CorsConfig::AllowAll).await;

    let check = app
        .clone()
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/models/999999/updates")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(check.status(), StatusCode::NOT_FOUND);

    let apply = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .method("POST")
                .uri("/api/models/999999/upgrade")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(apply.status(), StatusCode::NOT_FOUND);
}

/// The System settings tab loads this on mount, so a missing registration
/// would surface as an empty panel rather than a loud failure.
#[tokio::test]
async fn an_engine_status_route_returns_json() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/config/system/engines/llama")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

    // Reports whatever is installed on this machine, but the shape is fixed.
    assert!(json["installed"].is_boolean());
    assert!(json["binaryPath"].is_string());
    assert!(
        json.get("standing")
            .is_some_and(|v| v.is_string() || v.is_null()),
        "{json}"
    );
}

// ============================================================================
// Proxy API Tests - how a client connects, and the proof request
// ============================================================================

/// Both routes are the daemon's facts about a running endpoint, so with the
/// endpoint off each refuses with the one sentence every surface prints,
/// rather than answering with an address nobody can reach.
#[tokio::test]
async fn proxy_clients_and_prove_refuse_while_the_endpoint_is_off() {
    let app = test_app(CorsConfig::AllowAll).await;

    let response = app
        .clone()
        .oneshot(
            authed()
                .header("Host", "127.0.0.1:9887")
                .uri("/api/proxy/clients?model=1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let body_str = std::str::from_utf8(&body).unwrap();
    assert!(body_str.contains("the endpoint is off"), "{body_str}");

    let response = app
        .clone()
        .oneshot(
            authed()
                .method("POST")
                .header("Host", "127.0.0.1:9887")
                .header("content-type", "application/json")
                .uri("/api/proxy/prove")
                .body(Body::from(r#"{"model_id":1}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let body_str = std::str::from_utf8(&body).unwrap();
    assert!(body_str.contains("the endpoint is off"), "{body_str}");
    drop(app);
}
