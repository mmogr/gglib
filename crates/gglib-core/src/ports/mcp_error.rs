//! MCP service error types.
//!
//! This module defines service-level errors for MCP operations.

use thiserror::Error;

use super::McpRepositoryError;

/// Domain-specific errors for MCP service operations.
///
/// This error type wraps repository errors and adds service-level failure modes
/// without leaking infrastructure details (OS process errors, SQL errors, etc.).
#[derive(Debug, Error)]
pub enum McpServiceError {
    /// Repository operation failed.
    #[error(transparent)]
    Repository(#[from] McpRepositoryError),

    /// Server process failed to start.
    #[error("Failed to start MCP server: {0}")]
    StartFailed(String),

    /// Server process failed to stop.
    #[error("Failed to stop MCP server: {0}")]
    StopFailed(String),

    /// Server is not running (e.g., when trying to stop).
    #[error("MCP server not running: {0}")]
    NotRunning(String),

    /// Tool invocation failed.
    #[error("MCP tool error: {0}")]
    ToolError(String),

    /// Configuration validation error.
    #[error("Invalid MCP configuration: {0}")]
    InvalidConfig(String),

    /// Another server already has the name a server was to be given.
    #[error("An MCP server named '{0}' already exists; choose another name")]
    NameTaken(String),

    /// A server was to be given a name gglib keeps for itself: `builtin` is
    /// where the tool gateway lists gglib's own tools (`builtin__<tool>`).
    #[error("'{0}' is a name gglib keeps for its own tools; choose another name")]
    NameReserved(String),

    /// An environment variable was to be stored with a blank value. A blank
    /// is no secret, and storing one would delete the value an emptied field
    /// stood for (ADR 0027).
    #[error("{0} is blank: enter a value or remove the variable")]
    BlankEnvValue(String),

    /// A server stored under the name gglib keeps for its own tools was to
    /// be opened to paired devices. A device is never offered gglib's own
    /// tools by that name, so there is no other name to choose.
    #[error("'{0}' is gglib's own tools and is never opened to devices")]
    NeverOpened(String),
}

impl McpServiceError {
    /// Which failure this is, in a word a log line can hold: the error's own
    /// text can carry what a server or a caller wrote.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Repository(_) => "repository",
            Self::StartFailed(_) => "start_failed",
            Self::StopFailed(_) => "stop_failed",
            Self::NotRunning(_) => "not_running",
            Self::ToolError(_) => "tool_error",
            Self::InvalidConfig(_) => "invalid_config",
            Self::NameTaken(_) => "name_taken",
            Self::NameReserved(_) => "name_reserved",
            Self::BlankEnvValue(_) => "blank_env_value",
            Self::NeverOpened(_) => "never_opened",
        }
    }
}
