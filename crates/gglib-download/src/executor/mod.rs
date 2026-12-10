#![doc = include_str!("README.md")]
mod address;
mod feed;
mod limited;
pub(crate) mod native;
mod one_connection;
mod part_writer;
mod progress;
mod ranges;
mod source;

use std::future::Future;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use reqwest::Client;
use tokio_util::sync::CancellationToken;

use gglib_core::download::DownloadError;
use gglib_core::hub_limit::HubGate;

use crate::cli_exec::{
    FastDownloadRequest, NoticeCallback, PythonBridgeError, fast_helper_provisioned,
    run_fast_download,
};

use native::{NativeError, existing_len};

pub(crate) use progress::{FileCounter, known_size};
pub use progress::{FileProgress, ProgressCallback, RawCallback, RawProgress};

/// Shared HTTP client. `reqwest::Client` owns a connection pool, so building one
/// per file would throw away connection reuse across a sharded model.
///
/// Configuration lives in [`native::build_client`] — see it for why automatic
/// redirect following must stay off.
fn http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(native::build_client)
}

/// One file to fetch into a directory.
pub(crate) struct DownloadPlan<'a> {
    /// `owner/name` on `HuggingFace`.
    pub repo_id: &'a str,
    /// Branch, tag, or commit SHA.
    pub revision: &'a str,
    /// Directory the file lands in.
    pub destination: &'a Path,
    /// Path within the repository, relative to its root.
    pub file: &'a str,
    /// Bearer token for private repositories.
    pub token: Option<&'a str>,
    /// Re-fetch even if the file is already on disk.
    pub force: bool,
    /// Sink for the file's progress.
    pub progress: Option<ProgressCallback>,
    /// Sink for transient notes that carry no byte progress.
    pub notice: Option<NoticeCallback>,
    /// The file's size from `HuggingFace` metadata, when known.
    pub expected_size: Option<u64>,
    /// Cancellation token for the download.
    pub cancel: Option<CancellationToken>,
    /// Where the Hub's rate limit is kept: the native transport opens no
    /// connection while the allowance the file counts against is closed.
    pub gate: &'a HubGate,
    /// How many connections the native transport fetches a large file over
    /// at once (`ranges.rs`); one, or zero, fetches it over one.
    pub connections: usize,
}

/// Fetch the file `plan` names, whose bytes the native transport reads from
/// `url`: the address the Hub the download was resolved on gives for it
/// (`HfClientPort::file_url`).
///
/// The native Rust path is the default. The `hf_xet` accelerator is used only
/// when its environment is **already** provisioned on this machine — it is never
/// built implicitly, because that put a Python toolchain in the way of a new
/// user's first download. If the accelerator is present but fails, this falls
/// back to the native path rather than failing the download. A forced fetch
/// always takes the native path, which keeps the old file until the new one
/// is in place.
///
/// Both transports report to one [`FileCounter`], so the caller sees one
/// count for the file whichever of them moved its bytes, and sees it reach
/// the file's size only here, once the file is in place.
pub(crate) async fn download_file(plan: &DownloadPlan<'_>, url: &str) -> Result<(), DownloadError> {
    let accelerator =
        fast_helper_provisioned().then_some(|progress| run_accelerated(plan, progress));
    fetch(plan, accelerator, url).await
}

/// [`download_file`], given the accelerator to try first, when there is one,
/// and the address the native transport fetches from.
async fn fetch<A, F>(
    plan: &DownloadPlan<'_>,
    accelerator: Option<A>,
    url: &str,
) -> Result<(), DownloadError>
where
    A: FnOnce(RawCallback) -> F,
    F: Future<Output = Result<(), PythonBridgeError>>,
{
    let dest = plan.destination.join(plan.file);
    let counter = Arc::new(FileCounter::new(plan.expected_size, plan.progress.clone()));

    match accelerator {
        // A forced fetch goes native: the accelerator's Hub client deletes
        // the file it replaces before the first byte of its replacement.
        Some(_) if plan.force => {}
        Some(accelerate) => match accelerate(counter.raw_callback()).await {
            Ok(()) => {
                counter.finish(existing_len(&dest));
                return Ok(());
            }
            // A cancelled download is the user's decision, not an accelerator
            // failure — retrying it natively would be the opposite of what they
            // asked for.
            Err(PythonBridgeError::Cancelled) => return Err(DownloadError::Cancelled),
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "hf_xet accelerator failed, falling back to the native download path"
                );
                notify(
                    plan,
                    "accelerated download unavailable, using direct transfer…",
                );
                // The native path keeps its own partial file, so the count
                // of bytes on disk may start again. The notice says why.
                counter.restart();
            }
        },
        None => suggest_accelerator_once(plan),
    }

    run_native(plan, &dest, url, &counter).await?;
    counter.finish(existing_len(&dest));
    Ok(())
}

/// One-time (per process) hint that the optional `hf_xet` accelerator exists.
///
/// Once per process, not per plan: a sharded model runs one plan per shard,
/// and repeating the hint on every shard would read as nagging.
fn suggest_accelerator_once(plan: &DownloadPlan<'_>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SUGGESTED: AtomicBool = AtomicBool::new(false);
    if SUGGESTED.swap(true, Ordering::Relaxed) {
        return;
    }

    let hint = "using the built-in downloader — `gglib config fast-downloads \
                enable` turns on the optional hf_xet accelerator";
    tracing::info!("{hint}");
    notify(plan, hint);
}

/// Drive the pre-existing `hf_xet` helper.
async fn run_accelerated(
    plan: &DownloadPlan<'_>,
    progress: RawCallback,
) -> Result<(), PythonBridgeError> {
    let request = FastDownloadRequest {
        repo_id: plan.repo_id,
        revision: plan.revision,
        repo_type: "model",
        destination: plan.destination,
        file: plan.file,
        token: plan.token,
        force: plan.force,
        progress: Some(progress),
        notice: plan.notice.clone(),
        cancel_token: plan.cancel.clone(),
    };

    run_fast_download(&request).await
}

/// Fetch the file from `url` over plain HTTPS.
async fn run_native(
    plan: &DownloadPlan<'_>,
    dest: &Path,
    url: &str,
    counter: &Arc<FileCounter>,
) -> Result<(), DownloadError> {
    // A forced fetch (an upgrade) is pinned to its revision, and its bytes
    // land in a part of that revision's own.
    let commit = plan.force.then_some(plan.revision);
    if plan.force {
        // The old file stays in place until the new one is verified and
        // renamed over it. A part of this revision from an earlier attempt
        // is carried on from; any other part goes, its bytes being of
        // another revision.
        native::remove_other_parts(dest, &native::part_path_for(dest, commit));
    } else if dest.exists() {
        // Already here. The manager removes files that fail validation
        // before we are called, so anything still present is trusted.
        return Ok(());
    }

    let request = native::NativeDownload {
        url,
        dest,
        commit,
        token: plan.token,
        expected_size: known_size(plan.expected_size),
        progress: Some(counter.raw_callback()),
        cancel: plan.cancel.clone(),
        notice: plan.notice.clone(),
        stall_after: native::STALL_AFTER,
        ranges: ranges::RangePlan::for_connections(plan.connections),
    };

    native::download_gated(http_client(), &request, plan.gate)
        .await
        .map_err(to_download_error)
}

fn notify(plan: &DownloadPlan<'_>, message: &str) {
    if let Some(notice) = plan.notice.as_ref() {
        notice(message);
    }
}

/// Map the native path's errors onto the domain error the manager already
/// understands, preserving the distinctions the surfaces render differently.
fn to_download_error(e: NativeError) -> DownloadError {
    match e {
        NativeError::NotFound(what) => DownloadError::not_found(what),
        NativeError::Http { status, message } => {
            DownloadError::network_with_status(message, status)
        }
        NativeError::Network(message) | NativeError::Refused(message) => {
            DownloadError::network(message)
        }
        NativeError::ChecksumMismatch { expected, actual } => {
            DownloadError::integrity_failed(expected, actual)
        }
        NativeError::SizeMismatch { expected, actual } => {
            DownloadError::integrity_failed(format!("{expected} bytes"), format!("{actual} bytes"))
        }
        NativeError::Io { operation, message } => DownloadError::io(operation, message),
        NativeError::TooManyRedirects(url) => {
            DownloadError::network(format!("too many redirects for {url}"))
        }
        NativeError::Cancelled => DownloadError::Cancelled,
        NativeError::Stalled { kept, quiet } => {
            DownloadError::interrupted(kept, u32::try_from(quiet.as_secs()).unwrap_or(u32::MAX))
        }
        // A single refusal is waited out inside the transfer, and never
        // reaches here.
        e @ (NativeError::KeptLimited | NativeError::RateLimited(_)) => {
            DownloadError::network_with_status(e.to_string(), 429)
        }
        // A single quiet connection, or a CDN's refusal for now, is answered
        // with a reconnect inside the transfer, and a range answered whole
        // with one connection: none reaches here.
        e @ (NativeError::Quiet(_)
        | NativeError::Changed(_)
        | NativeError::Busy(_)
        | NativeError::RangeIgnored) => DownloadError::network(e.to_string()),
    }
}

#[cfg(test)]
pub(crate) mod hub_pair;

#[cfg(test)]
#[path = "native_progress_tests.rs"]
mod native_progress_tests;

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod fetch_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_found_maps_to_the_domain_not_found() {
        let mapped = to_download_error(NativeError::NotFound("u/r/f.gguf".into()));
        assert!(matches!(mapped, DownloadError::NotFound { .. }));
    }

    #[test]
    fn http_status_is_preserved_for_the_surfaces() {
        let mapped = to_download_error(NativeError::Http {
            status: 503,
            message: "unavailable".into(),
        });
        match mapped {
            DownloadError::Network { status_code, .. } => assert_eq!(status_code, Some(503)),
            other => panic!("expected Network, got {other:?}"),
        }
    }

    /// A download the Hub kept refusing says so, and keeps the status.
    #[test]
    fn a_download_kept_rate_limited_says_hugging_face_kept_limiting_it() {
        let mapped = to_download_error(NativeError::KeptLimited);
        assert_eq!(
            mapped.to_string(),
            "Network error: Hugging Face kept rate limiting the download: it refused it 5 \
             times in a row"
        );
        assert!(matches!(
            mapped,
            DownloadError::Network {
                status_code: Some(429),
                ..
            }
        ));
    }

    #[test]
    fn checksum_mismatch_maps_to_integrity_failed() {
        let mapped = to_download_error(NativeError::ChecksumMismatch {
            expected: "aa".into(),
            actual: "bb".into(),
        });
        assert!(matches!(mapped, DownloadError::IntegrityFailed { .. }));
    }
}
