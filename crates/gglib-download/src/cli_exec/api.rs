//! `HuggingFace` API operations for CLI.
//!
//! Provides search, browse, and quantization listing for CLI commands.
//! These operations don't require database access.

use std::sync::Arc;

use gglib_core::hub_limit::{HubGate, OnLimit};
use gglib_hf::{DefaultHfClient, HfClientConfig};

/// A Hub client that sends `token`, when there is one, as a bearer token on
/// every request, and meets the Hub's rate limit as `on_limit` says,
/// keeping it in `gate`.
pub(crate) fn hub_client(
    token: Option<String>,
    on_limit: OnLimit,
    gate: Arc<HubGate>,
) -> DefaultHfClient {
    DefaultHfClient::new(
        &HfClientConfig::default()
            .with_optional_token(token)
            .with_on_limit(on_limit)
            .with_gate(gate),
    )
}
