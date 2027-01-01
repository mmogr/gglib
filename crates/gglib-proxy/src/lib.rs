#![doc = include_str!(concat!(env!("OUT_DIR"), "/README_GENERATED.md"))]
// A std MutexGuard held across an .await starves the whole runtime the moment
// two tasks contend — the #721 daemon wedge was this bug class. The workspace
// lints only warn on it; here it is an error wherever clippy runs.
#![deny(clippy::await_holding_lock, clippy::await_holding_refcell_ref)]

// Public, like the eleven named below: gglib-axum installs this module's Host
// guard, origin guard and CORS layer in the daemon's router too.
pub mod access;
mod admin;
pub(crate) mod audit_records;
pub(crate) mod body_limit;
pub(crate) mod chats;
pub(crate) mod client_send;
// Crate-internal. Eleven stay `pub` below. Ten are the ones other crates name by
// path: control, dashboard, loopback, models, props, repair, runs,
// slot_eviction, slots, titles.
// The eleventh, template_caps_read, is public because `props::fetch_props` returns
// its `PropsReading`, which gglib-runtime reads.
// `server` is internal too — the root re-exports `serve`, which is all
// anyone needs from it.
// Without `test-support` the re-export below is absent, which is the point of
// gating it — but that also leaves `StreamConfig` and `restore_with_retry`
// with no public path, and this crate denies `unreachable_pub`. Said once
// here rather than at each of the two, and only for the configuration where
// it is true: with the feature on the lint applies normally, which is the
// configuration CI's `--all-features` clippy run checks.
#[cfg_attr(not(any(test, feature = "test-support")), allow(unreachable_pub))]
pub(crate) mod cache_lifecycle;
pub(crate) mod canonicalization;
pub(crate) mod connections;
pub mod control;
pub mod dashboard;
pub(crate) mod embeddings;
pub(crate) mod fallback_session;
// The published error codes' table, and in test builds the checks that hold
// it to the source and to docs/error-codes.json.
pub mod error_codes;
pub(crate) mod forward;
pub(crate) mod forward_unary;
// The edits a streamed frame takes on its way to the client.
pub(crate) mod frame_edit;
pub(crate) mod generation;
pub(crate) mod host_facts;
pub(crate) mod image_refusal;
// llama-server's frames, as the drain tests feed them.
#[cfg(test)]
pub(crate) mod llama_frame_fixtures;
// Public: the daemon mounts the same handler at `/api/images/generations`.
pub mod images;
pub(crate) mod images_stream;
mod interventions;
pub(crate) mod load_endpoint;
pub(crate) mod loop_guard;
pub(crate) mod loop_guard_end;
pub(crate) mod loop_guard_note;
pub(crate) mod loop_guard_step;
pub mod loopback;
pub(crate) mod mcp;
pub(crate) mod metrics;
pub(crate) mod model_detail_endpoint;
pub mod models;
pub(crate) mod models_endpoint;
pub(crate) mod observers;
pub(crate) mod profiles;
pub mod props;
pub(crate) mod refusal;
pub(crate) mod remote;
pub mod repair;
pub(crate) mod router;
pub mod runs;
#[allow(
    clippy::significant_drop_tightening,
    reason = "a guard's scope is its critical section, so this lint is never applied \
              in admission, residency or proxy lock code"
)]
pub(crate) mod sampling_audit;
pub(crate) mod serve_config;
pub(crate) mod server;
pub(crate) mod slot_cache_state;
pub mod slot_eviction;
pub mod slots;
pub(crate) mod slots_poller;
pub(crate) mod sse_stream;
pub mod template_caps_read;
pub mod titles;
pub(crate) mod token_calibration;
// Test builds only, but public under
// `test-support`: `gglib-cli`'s tests read the list as well as this crate's.
#[cfg(any(test, feature = "test-support"))]
pub mod tunnel_routes;
pub(crate) mod unary_body;

pub(crate) mod upstream_health;
pub(crate) mod upstream_read;
// Test-only: the objects this crate reads from llama-server, held to the
// pinned build's recording in contracts/upstream.
#[cfg(test)]
mod upstream_shape_tests;
pub(crate) mod usage_reading;

// What `POST /v1/gglib/models/{name}/load` answers, for a paired machine that reads it.
pub use host_facts::{FreeDiskReader, HostFacts, MachineNameReader};
pub use load_endpoint::LoadResponse;
pub use observers::ProxyObservers;
pub use serve_config::ServeConfig;
pub use server::serve;
// An agent run reads llama-server's reply past the proxy, under this same
// bound (`gglib-runtime`'s completion adapter; #1212).
pub use upstream_read::STREAM_IDLE_TIMEOUT;
// Named by this crate's own `tests/`, which link it as an external crate and so
// cannot see `#[cfg(test)]`. Re-exported rather than reopening
// `cache_lifecycle`, and gated so the export exists for the test build only —
// nothing in the workspace wants these two, and a release build should not carry
// them. Mirrors `gglib-db`'s `test-utils`.
#[cfg(any(test, feature = "test-support"))]
pub use cache_lifecycle::{StreamConfig, restore_with_retry};
// Same gate, same reason: `tests/` start `serve` inside
// `TEST_STREAM_BOUNDS.scope(..)` so a stall takes milliseconds, not minutes.
#[cfg(any(test, feature = "test-support"))]
pub use upstream_read::{StreamBounds, TEST_STREAM_BOUNDS};
