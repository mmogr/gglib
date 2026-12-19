//! Public configuration for the `HuggingFace` client.
//!
//! This module provides a stable public API for configuring the HF client.
//! The internal config is derived from this.

use std::sync::Arc;
use std::time::Duration;

use gglib_core::hub_limit::{HubGate, OnLimit};

/// Configuration for the `HuggingFace` client.
///
/// Use the builder pattern methods to customize the client configuration.
///
/// # Example
///
/// ```
/// use gglib_core::hub_limit::OnLimit;
/// use gglib_hf::HfClientConfig;
///
/// let config = HfClientConfig::new()
///     .with_optional_token(Some("hf_...".to_owned()))
///     .with_on_limit(OnLimit::Surface);
/// ```
#[derive(Debug, Clone)]
pub struct HfClientConfig {
    /// Base URL for the `HuggingFace` API
    pub(crate) base_url: String,
    /// Optional authentication token for private models
    pub(crate) token: Option<String>,
    /// Maximum number of retry attempts for transient errors
    pub(crate) max_retries: u8,
    /// Base delay for exponential backoff
    pub(crate) retry_base_delay: Duration,
    /// The gate the client keeps the Hub's rate limit in, when it shares
    /// one; with `None` it keeps its own.
    pub(crate) gate: Option<Arc<HubGate>>,
    /// What the client does at the Hub's rate limit.
    pub(crate) on_limit: OnLimit,
}

impl Default for HfClientConfig {
    fn default() -> Self {
        Self {
            base_url: "https://huggingface.co/api/models".to_string(),
            token: None,
            max_retries: 3,
            retry_base_delay: Duration::from_millis(500),
            gate: None,
            on_limit: OnLimit::Surface,
        }
    }
}

impl HfClientConfig {
    /// Create a new configuration with default settings.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set an optional authentication token.
    #[must_use]
    pub fn with_optional_token(mut self, token: Option<String>) -> Self {
        self.token = token;
        self
    }

    /// Whether requests made with this configuration carry a token.
    #[must_use]
    pub const fn has_token(&self) -> bool {
        self.token.is_some()
    }

    /// Keep the Hub's rate limit in `gate`, shared with whatever else asks
    /// the Hub from this address, rather than in a gate of the client's own.
    #[must_use]
    pub fn with_gate(mut self, gate: Arc<HubGate>) -> Self {
        self.gate = Some(gate);
        self
    }

    /// Meet the Hub's rate limit as `on_limit` says.
    ///
    /// Defaults to [`OnLimit::Surface`]: a refused request, and one asked of
    /// an allowance known to be spent, fail at once with the time the limit
    /// lifts.
    #[must_use]
    pub fn with_on_limit(mut self, on_limit: OnLimit) -> Self {
        self.on_limit = on_limit;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = HfClientConfig::new();
        assert_eq!(config.base_url, "https://huggingface.co/api/models");
        assert!(config.token.is_none());
        assert_eq!(config.max_retries, 3);
    }

    #[test]
    fn test_optional_token() {
        let with_token = HfClientConfig::new().with_optional_token(Some("token".to_string()));
        assert_eq!(with_token.token, Some("token".to_string()));

        let without_token = HfClientConfig::new().with_optional_token(None);
        assert!(without_token.token.is_none());
    }

    #[test]
    fn a_config_says_whether_it_holds_a_token() {
        let with = HfClientConfig::new().with_optional_token(Some("token".to_owned()));
        assert!(with.has_token());
        assert!(!HfClientConfig::new().has_token());
    }
}
