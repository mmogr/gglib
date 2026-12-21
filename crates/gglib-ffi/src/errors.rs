//! The one error every failing call of this library answers with.
//!
//! Each case is one an app words differently. The Hub's errors
//! ([`HfPortError`]) and the download manager's ([`DownloadError`]) map by
//! their class ([`ErrorClass`]), which `gglib-core` gives each.

use gglib_core::download::{DownloadError, ErrorClass, names_no_space};
use gglib_core::ports::{HfPortError, RepositoryError};

/// Why a call failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum GglibError {
    /// Hugging Face wants a token for this repository or file: it answered
    /// 401 or 403. The library asks with the token it was opened with, or
    /// else with the `HF_TOKEN` its process started with, which an app on a
    /// phone has none of.
    #[error("Hugging Face needs a token for this")]
    AuthRequired,
    /// No such repository, quantization, file or installed model: the Hub
    /// answered 404, or the library holds no model by that id.
    #[error("not found")]
    NotFound,
    /// Hugging Face is limiting this device's requests: it answered 429.
    #[error("Hugging Face is limiting requests")]
    RateLimited,
    /// The device has no room for what was being written.
    #[error("no space left on the device")]
    NoSpace,
    /// Hugging Face could not be reached, or its answer could not be read.
    #[error("network: {message}")]
    Network {
        /// What went wrong, in gglib's words.
        message: String,
    },
    /// A model needs a budget of `need` bytes and the device gives `have`.
    #[error("needs a budget of {need} bytes and the device gives {have}")]
    DoesNotFit {
        /// The smallest budget the model fits in, in bytes.
        need: u64,
        /// The budget the device gives, in bytes.
        have: u64,
    },
    /// Nothing in this build can run a model on this device.
    #[error("no engine on this device")]
    EngineUnavailable,
    /// Anything else, in gglib's own words.
    #[error("{message}")]
    Internal {
        /// What went wrong.
        message: String,
    },
}

impl GglibError {
    /// An [`Self::Internal`] carrying `error`'s words.
    pub(crate) fn internal(error: impl std::fmt::Display) -> Self {
        Self::Internal {
            message: error.to_string(),
        }
    }

    /// The error a failed file operation is: [`Self::NoSpace`] when the
    /// device is full, else [`Self::Internal`].
    pub(crate) fn from_io(error: &std::io::Error) -> Self {
        if error.kind() == std::io::ErrorKind::StorageFull || names_no_space(&error.to_string()) {
            Self::NoSpace
        } else {
            Self::internal(error)
        }
    }
}

impl GglibError {
    /// The error of `class`: the one table a download's errors and the Hub's
    /// are answered by. `detail` is what a network failure says, and `said`
    /// the whole sentence of an error this library has no case for.
    fn of_class(class: ErrorClass, detail: String, said: String) -> Self {
        match class {
            ErrorClass::NotFound => Self::NotFound,
            ErrorClass::TokenRequired => Self::AuthRequired,
            ErrorClass::RateLimited => Self::RateLimited,
            ErrorClass::NoSpace => Self::NoSpace,
            // An app has no case for a malformed ID, which is the Hub's to
            // answer as far as it knows.
            ErrorClass::Network | ErrorClass::Invalid => Self::Network { message: detail },
            ErrorClass::Conflict | ErrorClass::Internal => Self::Internal { message: said },
        }
    }
}

impl From<HfPortError> for GglibError {
    fn from(error: HfPortError) -> Self {
        Self::of_class(error.class(), error.detail(), error.detail())
    }
}

impl From<DownloadError> for GglibError {
    fn from(error: DownloadError) -> Self {
        Self::of_class(error.class(), error.detail(), error.to_string())
    }
}

impl From<RepositoryError> for GglibError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::NotFound(_) => Self::NotFound,
            other => Self::internal(other),
        }
    }
}

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;
