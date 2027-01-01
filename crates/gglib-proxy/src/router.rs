//! The proxy's router: which routes exist, and which guards wrap which.
//!
//! Everything about *layer order* lives here and is the whole of what this
//! file decides; `server.rs` is the composition root, and the handlers live
//! where their subject does.
//!
//! ```text
//! CorsLayer                outermost — answers OPTIONS preflight itself
//!   host_guard             every route, every path, always on
//!     origin_guard         every route: a change from another site is refused
//!       remote_marker      every route: is this request tunnelled?
//!         (route match)
//!           bearer_guard   the protected group only
//!             device_gate  the protected group: tunnelled ⇒ names a device
//!               mcp_tunnel_guard   /mcp only: tunnelled ⇒ refused, always
//!               named_device_only  /v1/gglib/chats and /v1/gglib/attachments:
//!                                  a named device, never local
//!                 handler
//! ```
//!
//! gglib's own routes are under `/v1/gglib/`; the rest of `/v1` is `OpenAI`'s.
//! A path no route serves, and a method a route does not take, are answered
//! in the error envelope by `refusal`. A wrong method is answered inside its
//! route's guards, so it is refused as the route's right method would be
//! first; an unknown path is answered inside the guards above the match.
//!
//! `/health` sits outside the bearer group on purpose: it is polled before
//! anyone has credentials. It is still behind the Host guard. Pairing has no
//! route here: the tunnel edge answers a pairing request itself and never
//! forwards it.

use std::sync::Arc;

use axum::middleware::from_fn_with_state;
use axum::{
    Router,
    routing::{get, post, put},
};
use gglib_core::ProxyAccessConfig;
use gglib_core::access::{ApiKeySource, BearerPolicy};

use crate::mcp::handlers::{delete_mcp, get_mcp, post_mcp};
use crate::server::{
    AppState, chat_completions, handle_proxy_status, handle_proxy_status_stream, health_check,
};

/// Assemble the router over a built [`AppState`].
pub(crate) fn build(state: AppState, access: &ProxyAccessConfig) -> Router {
    // `/mcp` carries one guard of its own. A request that arrived through the
    // tunnel never reaches it, because `invoke_tool` starts any MCP server
    // configured on this machine — a leaked token with a shell server
    // configured is remote code execution, not free inference (ADR 0012).
    let mcp = Router::new()
        .route("/mcp", post(post_mcp).get(get_mcp).delete(delete_mcp))
        .method_not_allowed_fallback(crate::refusal::method_not_allowed)
        .route_layer(axum::middleware::from_fn(crate::remote::mcp_tunnel_guard));

    // The hub's chats and their images, for a paired device only: this
    // machine reads them at `/api`, and a key-holder on a LAN bind must not
    // read every chat.
    let chats = Router::new()
        .route("/v1/gglib/chats", get(crate::chats::list_chats))
        .route("/v1/gglib/chats/{id}", get(crate::chats::open_chat))
        // A change to one, made as the hub's own page makes it (ADR 0017).
        .route(
            "/v1/gglib/chats/{id}/changes",
            post(crate::chats::change_chat),
        )
        // A picture drawn again, kept beside the one a tool drew (ADR 0018).
        .route(
            "/v1/gglib/chats/{id}/pictures",
            post(crate::chats::keep_picture),
        )
        // The images their turns carry: sent once, read back by id.
        .route(
            "/v1/gglib/attachments",
            post(crate::chats::upload_attachment).layer(crate::chats::body_limit()),
        )
        .route(
            "/v1/gglib/attachments/{id}",
            get(crate::chats::fetch_attachment),
        )
        .method_not_allowed_fallback(crate::refusal::method_not_allowed)
        .route_layer(axum::middleware::from_fn(crate::chats::named_device_only));

    // Everything a client can reach with credentials. Grouped separately from
    // `/health` so `route_layer` can require the bearer token here without
    // closing the one endpoint a supervisor or a load balancer needs to poll
    // before it has any credentials to poll with.
    let mut protected = Router::new()
        .route("/v1/models", get(crate::models_endpoint::list_models))
        .route(
            "/v1/models/{name}",
            get(crate::models_endpoint::retrieve_model),
        )
        .route(
            "/v1/gglib/models/{name}/load",
            post(crate::load_endpoint::load_model),
        )
        .route(
            "/v1/gglib/models/{name}/detail",
            get(crate::model_detail_endpoint::model_detail),
        )
        .route(
            "/v1/chat/completions",
            post(chat_completions).layer(crate::body_limit::layer()),
        )
        // A press that ends a reply's thinking: never admitted (`control.rs`).
        .route(
            "/v1/chat/completions/control",
            post(crate::control::control),
        )
        // A chat's title, asked of a model: a turn's worth of use, like a
        // chat, and its questions as long as that chat's own.
        .route(
            "/v1/gglib/titles",
            post(crate::titles::titles).layer(crate::body_limit::layer()),
        )
        .route("/v1/embeddings", post(crate::embeddings::embeddings))
        // Drawing, local or paired: a turn's worth of use, like a chat.
        .route(
            "/v1/images/generations",
            post(crate::images::generations_route).layer(crate::body_limit::layer()),
        )
        .route(
            "/v1/gglib/images/drawing",
            get(crate::images::drawing_route),
        )
        .route("/v1/gglib/proxy/status", get(handle_proxy_status))
        .route(
            "/v1/gglib/proxy/status/stream",
            get(handle_proxy_status_stream),
        )
        .route(
            "/v1/gglib/proxy/cache/clear",
            post(crate::admin::handle_proxy_cache_clear),
        )
        .route(
            "/v1/gglib/proxy/shutdown",
            post(crate::admin::handle_proxy_shutdown),
        )
        .merge(runs())
        .merge(chats)
        .merge(mcp);

    // Unconditional: a key set after this process started has to have a layer
    // to be enforced by. Which key it is, and whether one is required at all,
    // is re-decided per request from the settings cache below.
    let policy = match access.api_key_source {
        ApiKeySource::Flag => BearerPolicy::pinned(access.api_key.as_deref().unwrap_or_default()),
        _ => BearerPolicy::tracking(access.api_key.as_deref(), Arc::clone(&state.settings)),
    };
    // Inside the bearer guard, because the earlier `route_layer` is the inner
    // one: a request that fails the bearer never reaches this, and one that
    // passes it still has to name a device. That ordering is the point —
    // `ServeOptions::backend_auth` makes the bearer a header modelpipe wrote,
    // so for tunnelled traffic this is the only check left that can refuse.
    // A wrong method is answered inside both guards, as in each group above:
    // the method fallback is set before the guards that wrap it.
    protected = protected.method_not_allowed_fallback(crate::refusal::method_not_allowed);
    protected = protected.route_layer(axum::middleware::from_fn(crate::remote::device_gate));
    protected = protected.route_layer(from_fn_with_state(policy, crate::access::bearer_guard));

    let marker = from_fn_with_state(state.clone(), crate::remote::remote_marker);
    Router::new()
        .route("/health", get(health_check))
        .merge(protected)
        // `/health` alone takes this method fallback: each group above set
        // its own inside its guards, and this one does not replace those.
        // Both are set before the layers below, which wrap them.
        .method_not_allowed_fallback(crate::refusal::method_not_allowed)
        .fallback(crate::refusal::unknown_route)
        // Reads the tunnel markers the serve side sets, and records the
        // request as tunnelled for the gate above and the status surface.
        // Inside the Host guard: a request the guard refuses is not counted.
        .layer(marker)
        // A change a page on another site sends is refused, judged by the
        // same config the CORS layer below answers from. Inside the Host
        // guard, which vouches for the `Host` a same-origin page is matched
        // against; outside the marker, so a refused request is not counted.
        .layer(axum::middleware::from_fn_with_state(
            Arc::new(access.cors.clone()),
            crate::access::origin_guard::<ProxyAccessConfig>,
        ))
        // Host allowlist: always on, and outside the router so it covers
        // `/health` and unmatched paths too. This is the DNS-rebinding guard;
        // see the `access` module for why CORS alone does not cover it.
        .layer(axum::middleware::from_fn_with_state(
            Arc::new(access.clone()),
            crate::access::host_guard::<ProxyAccessConfig>,
        ))
        // CORS, built from `access.cors`, whichever policy that is: an origin
        // reads an answer exactly when the policy allows it, which is the test
        // the origin guard above asks too.
        //
        // Outermost deliberately: it answers OPTIONS preflight itself, and a
        // preflight that reached the guards above would be refused for carrying
        // credentials it is not allowed to carry yet.
        .layer(crate::access::build_cors_layer(&access.cors))
        .with_state(state)
}

/// A paired device's own runs: the scope is read from the marker, so a
/// device reaches only what it started (ADR 0013's amendment). Merged into
/// the protected group, whose guards and method fallback wrap it.
fn runs() -> Router<AppState> {
    Router::new()
        .route("/v1/gglib/runs", get(crate::runs::list_runs))
        .route(
            "/v1/gglib/runs/{id}",
            put(crate::runs::put_run)
                .layer(crate::body_limit::layer())
                .get(crate::runs::get_run),
        )
        .route("/v1/gglib/runs/{id}/events", get(crate::runs::run_events))
        .route("/v1/gglib/runs/{id}/cancel", post(crate::runs::cancel_run))
        .route(
            "/v1/gglib/runs/{id}/wrap-up",
            post(crate::runs::wrap_up_run),
        )
}

#[cfg(test)]
#[path = "router_tests.rs"]
mod router_tests;
