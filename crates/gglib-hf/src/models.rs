//! Internal API response types for `HuggingFace` Hub.
//!
//! These types are internal to `gglib-hf` and are not exposed to consumers.
//! External consumers should use the port DTOs defined in `gglib-core`.

use url::Url;

// ============================================================================
// Configuration (used internally, see config.rs for public config)
// ============================================================================

/// Internal configuration for the `HuggingFace` client.
#[derive(Debug, Clone)]
pub struct HfConfig {
    /// Base URL for the `HuggingFace` API (default: <https://huggingface.co/api/models>)
    pub base_url: Url,
    /// Optional authentication token for private models
    pub token: Option<String>,
    /// Maximum number of retry attempts for transient errors (default: 3)
    pub max_retries: u8,
    /// Base delay in milliseconds for exponential backoff (default: 500)
    pub retry_base_delay_ms: u64,
}

impl Default for HfConfig {
    fn default() -> Self {
        Self {
            base_url: Url::parse("https://huggingface.co/api/models")
                .expect("default HF API URL is valid"),
            token: None,
            max_retries: 3,
            retry_base_delay_ms: 500,
        }
    }
}

// ============================================================================
// Repository Reference
// ============================================================================

/// Reference to a `HuggingFace` repository.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct HfRepoRef {
    /// Repository owner (user or organization)
    pub owner: String,
    /// Repository name
    pub name: String,
}

impl HfRepoRef {
    /// Create a new repository reference.
    ///
    /// Test-only: production builds every `HfRepoRef` through [`Self::parse`],
    /// from a `owner/name` string off the wire or the CLI.
    #[cfg(test)]
    pub(crate) fn new(owner: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            owner: owner.into(),
            name: name.into(),
        }
    }

    /// Parse a repository reference from a model ID string.
    pub(crate) fn parse(model_id: &str) -> Option<Self> {
        let parts: Vec<&str> = model_id.splitn(2, '/').collect();
        if parts.len() == 2 && !parts[0].is_empty() && !parts[1].is_empty() {
            Some(Self {
                owner: parts[0].to_string(),
                name: parts[1].to_string(),
            })
        } else {
            None
        }
    }

    /// Get the full model ID (owner/name).
    pub(crate) fn id(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

impl std::fmt::Display for HfRepoRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hf_config_default() {
        let config = HfConfig::default();
        assert_eq!(
            config.base_url.as_str(),
            "https://huggingface.co/api/models"
        );
        assert!(config.token.is_none());
        assert_eq!(config.max_retries, 3);
    }

    #[test]
    fn test_hf_repo_ref_parse() {
        let repo = HfRepoRef::parse("TheBloke/Llama-2-7B-GGUF").unwrap();
        assert_eq!(repo.owner, "TheBloke");
        assert_eq!(repo.name, "Llama-2-7B-GGUF");
        assert_eq!(repo.id(), "TheBloke/Llama-2-7B-GGUF");
    }

    #[test]
    fn test_hf_repo_ref_parse_invalid() {
        assert!(HfRepoRef::parse("no-slash").is_none());
        assert!(HfRepoRef::parse("/no-owner").is_none());
        assert!(HfRepoRef::parse("no-name/").is_none());
        assert!(HfRepoRef::parse("").is_none());
    }
}
