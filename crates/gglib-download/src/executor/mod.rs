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
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

use reqwest::Client;
use tokio_util::sync::CancellationToken;

use gglib_core::download::{DownloadError, format_size};
use gglib_core::hub_limit::HubGate;
use sha2::Digest;

use native::{NativeError, existing_len};

pub(crate) use progress::{FileCounter, known_size};
pub use progress::{FileProgress, NoticeCallback, ProgressCallback, RawCallback, RawProgress};

/// Shared HTTP client. `reqwest::Client` owns a connection pool, so building one
/// per file would throw away connection reuse across a sharded model.
///
/// Configuration lives in [`native::build_client`] — see it for why automatic
/// redirect following must stay off.
fn http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(native::build_client)
}

/// Asked before a file already at a destination is replaced, with its path:
/// `Err` holds the sentence the replacement is refused with, as when a model
/// being served uses the file.
pub(crate) type ReplaceGuard =
    Arc<dyn Fn(PathBuf) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send>> + Send + Sync>;

/// Ask `guard`, when there is one, whether the file at `dest` may be
/// replaced.
pub(crate) async fn may_replace(guard: Option<&ReplaceGuard>, dest: &Path) -> Result<(), String> {
    match guard {
        Some(guard) => guard(dest.to_path_buf()).await,
        None => Ok(()),
    }
}

/// One file to fetch into a directory.
pub(crate) struct DownloadPlan<'a> {
    /// `owner/name` on `HuggingFace`.
    pub repo_id: &'a str,
    /// The commit the file is fetched at, as the download was resolved.
    pub revision: &'a str,
    /// Directory the file lands in.
    pub destination: &'a Path,
    /// Path within the repository, relative to its root.
    pub file: &'a str,
    /// Bearer token for private repositories.
    pub token: Option<&'a str>,
    /// Sink for the file's progress.
    pub progress: Option<ProgressCallback>,
    /// Sink for transient notes that carry no byte progress.
    pub notice: Option<NoticeCallback>,
    /// The file's size at that commit, as the Hub lists it.
    pub size: u64,
    /// The file's SHA-256 at that commit, as the Hub lists it: a file on
    /// disk is kept when it hashes to it, and every byte fetched is checked
    /// against it.
    pub sha256: &'a str,
    /// Cancellation token for the download.
    pub cancel: Option<CancellationToken>,
    /// Where the Hub's rate limit is kept: the native transport opens no
    /// connection while the allowance the file counts against is closed.
    pub gate: &'a HubGate,
    /// How many connections the native transport fetches a large file over
    /// at once (`ranges.rs`); one, or zero, fetches it over one.
    pub connections: usize,
    /// Asked before a file of other bytes at the destination is fetched
    /// again, and again just before the verified copy is renamed over it.
    pub replace_guard: Option<ReplaceGuard>,
}

/// What became of a file a plan named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Landed {
    /// The file at the destination already hashed to the plan's SHA-256,
    /// and was kept: nothing was asked of the Hub for it.
    Adopted,
    /// The file was fetched, verified and put in place, over any copy that
    /// was there.
    Fetched,
}

/// Bring the file `plan` names into place, and say how.
///
/// A file already at the destination is hashed first, in the caller's task
/// with a note on the row: one that hashes to the plan's SHA-256 is kept
/// ([`Landed::Adopted`]). Otherwise the native transport fetches it from
/// `url`, the address the Hub the download was resolved on gives for it
/// (`HfClientPort::file_url`), and a file of other bytes stays where it is
/// until the verified copy is renamed over it ([`Landed::Fetched`]). The
/// plan's replace guard is asked before such a file is fetched again, and
/// again before the rename; a refusal at the rename leaves the verified
/// part, which the next fetch puts in place with nothing asked of the Hub.
/// The caller sees the file's count reach its size only here, once the file
/// is in place.
pub(crate) async fn download_file(
    plan: &DownloadPlan<'_>,
    url: &str,
) -> Result<Landed, DownloadError> {
    let dest = plan.destination.join(plan.file);
    let counter = Arc::new(FileCounter::new(Some(plan.size), plan.progress.clone()));
    let landed = if on_disk_already(plan, &dest).await? {
        // The whole file is here: no part of it is needed, these bytes'
        // own included.
        native::remove_other_parts(&dest, &dest);
        Landed::Adopted
    } else {
        if dest.exists() {
            may_replace(plan.replace_guard.as_ref(), &dest)
                .await
                .map_err(DownloadError::conflict)?;
        }
        run_native(plan, &dest, url, &counter).await?;
        Landed::Fetched
    };
    counter.finish(existing_len(&dest));
    Ok(landed)
}

/// Whether the file at `dest` is the one `plan` names: as long as its size,
/// and hashing to its SHA-256. It is read whole on a blocking thread, with
/// a note on the row while it runs; a cancel stops the read.
async fn on_disk_already(plan: &DownloadPlan<'_>, dest: &Path) -> Result<bool, DownloadError> {
    let Ok(metadata) = std::fs::metadata(dest) else {
        return Ok(false);
    };
    if !metadata.is_file() || metadata.len() != plan.size {
        return Ok(false);
    }
    if let Some(notice) = plan.notice.as_ref() {
        notice(&format!(
            "checking the {} already on disk…",
            format_size(plan.size)
        ));
    }
    let hasher = native::hash_part(dest, plan.size, plan.cancel.as_ref())
        .await
        .map_err(to_download_error)?;
    Ok(native::hex(&hasher.finalize()).eq_ignore_ascii_case(plan.sha256))
}

/// Fetch the file from `url` over plain HTTPS, to the part named for its
/// SHA-256, every other part of it removed first, and rename it over
/// whatever is at the destination once verified.
async fn run_native(
    plan: &DownloadPlan<'_>,
    dest: &Path,
    url: &str,
    counter: &Arc<FileCounter>,
) -> Result<(), DownloadError> {
    // A part of these bytes from an earlier attempt is carried on from; any
    // other part goes, its bytes being another file's.
    native::remove_other_parts(dest, &native::part_path_for(dest, plan.sha256));

    let request = native::NativeDownload {
        url,
        dest,
        sha256: plan.sha256.to_owned(),
        replace_guard: plan.replace_guard.clone(),
        token: plan.token,
        expected_size: known_size(Some(plan.size)),
        progress: Some(counter.raw_callback()),
        cancel: plan.cancel.clone(),
        notice: plan.notice.clone(),
        stall_after: native::STALL_AFTER,
        ranges: ranges::RangePlan::for_connections(plan.connections),
    };

    native::download_gated(http_client(), &request, plan.gate)
        .await
        .map_err(|e| match e {
            NativeError::OtherBytes { listed, given } => other_bytes(plan, dest, &listed, &given),
            // A gated repository lists its files and refuses their bytes.
            NativeError::Http {
                status: 401 | 403, ..
            } => DownloadError::token_required(plan.repo_id),
            e => to_download_error(e),
        })
}

/// The integrity error of a transfer the Hub said is of other bytes than
/// `listed`, the plan's SHA-256, before any was taken: it names the file
/// and the commit.
fn other_bytes(plan: &DownloadPlan<'_>, dest: &Path, listed: &str, given: &str) -> DownloadError {
    let file = dest.file_name().map_or_else(
        || plan.file.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    DownloadError::integrity_failed(
        format!("{listed} for {file}"),
        format!(
            "{given}: Hugging Face gives other bytes for {file} at commit {}",
            plan.revision
        ),
    )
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
        NativeError::ChecksumMismatch { expected, actual }
        | NativeError::OtherBytes {
            listed: expected,
            given: actual,
        } => DownloadError::integrity_failed(expected, actual),
        NativeError::SizeMismatch { expected, actual } => {
            DownloadError::integrity_failed(format!("{expected} bytes"), format!("{actual} bytes"))
        }
        NativeError::Io { operation, message } => DownloadError::io(operation, message),
        NativeError::InUse(why) => DownloadError::conflict(why),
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
