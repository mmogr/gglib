//! What a failed download, or a failed question to the Hub, is to whoever
//! asked: one small set of classes, which every surface answers by.
//!
//! [`DownloadError::class`] and [`HfPortError::class`] are the one place an
//! error is judged. The HTTP routes give each class a status, and the phone
//! library one of its own errors.

use super::errors::DownloadError;
use crate::ports::huggingface::HfPortError;

/// The class of a [`DownloadError`] or an [`HfPortError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorClass {
    /// What was asked for is not there: a repository, a variant, a file, or
    /// a download in the queue.
    NotFound,
    /// What was asked for could not be anything: the caller's to correct.
    Invalid,
    /// Hugging Face wants a token that may read the repository.
    TokenRequired,
    /// Hugging Face's rate limit refused a request, or would have.
    RateLimited,
    /// The library, the queue or a model being served stands in the way.
    Conflict,
    /// The disk has no room for what was to be written.
    NoSpace,
    /// Hugging Face could not be reached, or its answer could not be used.
    Network,
    /// Anything else.
    Internal,
}

impl DownloadError {
    /// What this error is to whoever asked for the download.
    #[must_use]
    pub fn class(&self) -> ErrorClass {
        match self {
            Self::NotFound { .. } | Self::NotInQueue { .. } => ErrorClass::NotFound,
            Self::InvalidRequest { .. } => ErrorClass::Invalid,
            Self::TokenRequired { .. } => ErrorClass::TokenRequired,
            Self::HubLimited { .. }
            | Self::Network {
                status_code: Some(429),
                ..
            } => ErrorClass::RateLimited,
            Self::Conflict { .. }
            | Self::AlreadyQueued { .. }
            | Self::QueueFull { .. }
            | Self::Cancelled => ErrorClass::Conflict,
            Self::NoSpace { .. } => ErrorClass::NoSpace,
            Self::Io { message, .. } if names_no_space(message) => ErrorClass::NoSpace,
            Self::Network { .. } | Self::HubUnreadable { .. } | Self::Interrupted { .. } => {
                ErrorClass::Network
            }
            Self::Io { .. }
            | Self::ResolutionFailed { .. }
            | Self::IntegrityFailed { .. }
            | Self::Other { .. } => ErrorClass::Internal,
        }
    }

    /// What went wrong, without the label the error's own text leads a
    /// missing thing or a network failure with: for a surface that words the
    /// class itself.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::NotFound { message } | Self::Network { message, .. } => message.clone(),
            other => other.to_string(),
        }
    }
}

impl HfPortError {
    /// What this error is to whoever asked the Hub.
    #[must_use]
    pub const fn class(&self) -> ErrorClass {
        match self {
            Self::ModelNotFound { .. }
            | Self::QuantizationNotFound { .. }
            | Self::FileNotFound { .. } => ErrorClass::NotFound,
            Self::InvalidModelId { .. } => ErrorClass::Invalid,
            Self::AuthRequired { .. } => ErrorClass::TokenRequired,
            Self::RateLimited { .. } => ErrorClass::RateLimited,
            Self::Network { .. } | Self::InvalidResponse { .. } => ErrorClass::Network,
            Self::Configuration { .. } => ErrorClass::Internal,
        }
    }

    /// What went wrong, without the label the error's own text leads a
    /// network failure with, as [`DownloadError::detail`] gives it.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Network { message }
            | Self::InvalidResponse { message }
            | Self::Configuration { message } => message.clone(),
            other => other.to_string(),
        }
    }
}

/// A Hub error met on the way to a download, as the download's own error of
/// the same class.
impl From<HfPortError> for DownloadError {
    fn from(error: HfPortError) -> Self {
        match error {
            HfPortError::RateLimited { bucket, resets_in } => Self::HubLimited {
                bucket: bucket.name().to_owned(),
                resets_in,
            },
            HfPortError::AuthRequired { model_id } => Self::TokenRequired { repo: model_id },
            HfPortError::ModelNotFound { .. }
            | HfPortError::QuantizationNotFound { .. }
            | HfPortError::FileNotFound { .. } => Self::not_found(error.to_string()),
            HfPortError::Network { message } => Self::network(message),
            HfPortError::InvalidModelId { .. } => Self::InvalidRequest {
                message: error.to_string(),
            },
            HfPortError::InvalidResponse { .. } => Self::HubUnreadable {
                message: error.to_string(),
            },
            HfPortError::Configuration { .. } => Self::other(error.to_string()),
        }
    }
}

/// The OS's code for a full disk: `ENOSPC` on Apple platforms and Linux,
/// `ERROR_DISK_FULL` on Windows.
#[cfg(not(windows))]
const DISK_FULL: i32 = 28;
#[cfg(windows)]
const DISK_FULL: i32 = 112;

/// Whether `text` holds the OS's words for a full disk, as an I/O error
/// turned into text by `to_string` carries them.
#[must_use]
pub fn names_no_space(text: &str) -> bool {
    text.contains(&std::io::Error::from_raw_os_error(DISK_FULL).to_string())
}

#[cfg(test)]
#[path = "error_class_tests.rs"]
mod tests;
