//! Where one pass's bytes come from, and where they go in the file.
//!
//! With one connection, as ever, the answer to the file from the part's
//! length. With more, the file is found with no second walk
//! (`Address::find`): a file the asked origin serves itself is read from
//! that answer over one connection; one on another origin, of a known size,
//! is fetched in ranges when more than the plan's least is left after the
//! part, and otherwise over one connection to the address found.

use reqwest::{Response, StatusCode};

use super::address::{Address, Answer, Found, Located};
use super::native::{NativeDownload, NativeError, check_range, total_size};
use super::ranges::RangePlan;

/// What a pass has to do.
pub(super) enum Pass {
    /// Nothing: the part holds the whole file already. Check it against
    /// this digest.
    Whole(Option<String>),
    /// Feed the part as placed.
    Feed(Placed),
}

/// Where a pass's bytes come from, where they go in the file, and what the
/// source says of the file.
pub(super) struct Placed {
    /// The file's SHA-256, as the walk that found it gave it.
    pub(super) digest: Option<String>,
    /// The file's size, as the source states it.
    pub(super) total: Option<u64>,
    /// The byte of the file the source's first byte is: the part's length
    /// when it carries the part on, else 0, and the part is written anew.
    pub(super) start_at: u64,
    pub(super) feeder: Feeder,
}

/// Which way a pass's bytes are fetched.
pub(super) enum Feeder {
    /// One connection's answer.
    One(Response),
    /// Ranges, at once, of the file at `there`, `size` bytes long.
    Ranges { there: Located, size: u64 },
}

/// What a pass over `plan` does for a part of `resume_from` bytes.
pub(super) async fn place(
    address: &Address<'_>,
    req: &NativeDownload<'_>,
    plan: RangePlan,
    resume_from: u64,
) -> Result<Pass, NativeError> {
    if plan.is_one_connection() {
        return one(address.open(resume_from).await?, req, resume_from);
    }
    let there = match address.find(resume_from).await? {
        Found::Here(answer) => return one(answer, req, resume_from),
        Found::There(there) => there,
    };
    match there.size {
        Some(size) if resume_from > 0 && size <= resume_from => Ok(Pass::Whole(there.digest)),
        Some(size) if size - resume_from > plan.least_left => Ok(Pass::Feed(Placed {
            digest: there.digest.clone(),
            total: Some(size),
            start_at: resume_from,
            feeder: Feeder::Ranges { there, size },
        })),
        _ => one(address.open(resume_from).await?, req, resume_from),
    }
}

/// What a pass does with one connection's `answer` to the file from
/// `resume_from`; or the refusal it is.
fn one(answer: Answer, req: &NativeDownload<'_>, resume_from: u64) -> Result<Pass, NativeError> {
    let status = answer.response.status();
    // A range past the end: the server has all of it already.
    if status == StatusCode::RANGE_NOT_SATISFIABLE && resume_from > 0 {
        return Ok(Pass::Whole(answer.digest));
    }
    if !status.is_success() {
        return Err(refusal(status, req));
    }

    // A 200 to a ranged request means the server ignored the range: the body is
    // the whole file, so anything already on disk is stale.
    let appending = resume_from > 0 && status == StatusCode::PARTIAL_CONTENT;
    let start_at = if appending { resume_from } else { 0 };
    if appending {
        check_range(answer.response.headers(), resume_from, req.expected_size)?;
    }

    // From another origin, the size the Hub gave on the redirect, so a
    // reconnect is compared with what the lookup said, not with the CDN.
    let total = answer
        .size
        .or_else(|| total_size(answer.response.headers(), start_at));
    Ok(Pass::Feed(Placed {
        digest: answer.digest,
        total,
        start_at,
        feeder: Feeder::One(answer.response),
    }))
}

/// The refusal an answer of `status`, not a success, is.
pub(super) fn refusal(status: StatusCode, req: &NativeDownload<'_>) -> NativeError {
    if status == StatusCode::NOT_FOUND {
        return NativeError::NotFound(req.url.to_string());
    }
    NativeError::Http {
        status: status.as_u16(),
        message: format!("download failed for {}", req.url),
    }
}
