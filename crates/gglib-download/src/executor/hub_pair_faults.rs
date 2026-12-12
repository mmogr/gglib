//! How the stand-in pair serves a file's bytes, and the CDN's fault rules,
//! each picked by the bytes a request asks for and never by its arrival.

use std::io;
use std::ops::Range;
use std::sync::Mutex;
use std::time::Duration;

use gglib_test_http::Request;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use super::{answer, head};

/// What the CDN does to a request a [`Rule`] picks.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fault {
    /// Wait this long before the first byte of the answer, then answer.
    Delay(Duration),
    /// Send the head and the first `after` bytes, then send nothing more and
    /// keep the connection open until the pair is dropped.
    Stall { after: usize },
    /// Send the head and the first `after` bytes, then drop the connection.
    Cut { after: usize },
    /// Answer `429` with `Retry-After: t`.
    Limited { t: u64 },
    /// Ignore `Range`: answer `200` with the whole body, and no
    /// `Accept-Ranges`.
    IgnoreRange,
    /// Answer this status with a short text body, such as 401.
    Status(u16),
    /// Lapse every CDN address given so far and answer `403`, as a signature
    /// that runs out mid-download is. Later requests with any of those
    /// addresses get `403` too; a fresh lookup's address works.
    Lapse,
}

/// A fault for the requests whose first byte asked for falls in a span of
/// the file (a request without `Range` asks from byte 0).
#[derive(Clone)]
pub(crate) struct Rule {
    span: Range<usize>,
    fault: Fault,
    turns: usize,
}

impl Rule {
    /// `fault` for every request that starts inside `span`.
    pub(crate) fn span(span: Range<usize>, fault: Fault) -> Self {
        Self {
            span,
            fault,
            turns: usize::MAX,
        }
    }

    /// `fault` for chunk `index` of chunks `size` bytes long: every request
    /// that starts inside it, so a retry from part-way through still matches.
    pub(crate) fn chunk(index: usize, size: usize, fault: Fault) -> Self {
        Self::span(index * size..(index + 1) * size, fault)
    }

    /// Only the first `n` requests this rule matches, so a later one for the
    /// same bytes is answered normally.
    pub(crate) fn first(self, n: usize) -> Self {
        Self { turns: n, ..self }
    }
}

/// The fault of the first rule that matches `request` and has turns left,
/// spending one of its turns.
pub(super) fn pick(rules: &Mutex<Vec<Rule>>, request: &Request) -> Option<Fault> {
    let start = asked(request).map_or(0, |(start, _)| start);
    rules
        .lock()
        .unwrap()
        .iter_mut()
        .find(|rule| rule.turns > 0 && rule.span.contains(&start))
        .map(|rule| {
            rule.turns -= 1;
            rule.fault
        })
}

/// The first and, when given, last byte of a `Range: bytes=a-b` or
/// `bytes=a-`. Any other form is ignored, as a server ignores a `Range` it
/// cannot read.
fn asked(request: &Request) -> Option<(usize, Option<usize>)> {
    let (start, end) = request
        .header("range")?
        .strip_prefix("bytes=")?
        .split_once('-')?;
    let start = start.parse().ok()?;
    if end.is_empty() {
        return Some((start, None));
    }
    let end = end.parse().ok()?;
    (end >= start).then_some((start, Some(end)))
}

/// Serve `body` with `extra` headers and `Accept-Ranges`, honouring `Range`
/// unless `fault` says otherwise. [`Fault::Lapse`] is the caller's to
/// answer, since it changes the pair.
pub(super) async fn send_file(
    stream: &mut TcpStream,
    request: &Request,
    body: &[u8],
    extra: &[(&str, String)],
    fault: Option<Fault>,
) -> io::Result<()> {
    let mut range = asked(request);
    match fault {
        Some(Fault::Limited { t }) => {
            let headers = [("Retry-After", t.to_string())];
            return answer(stream, "429 Too Many Requests", &headers, b"").await;
        }
        Some(Fault::Status(code)) => {
            let status = format!("{code} Refused");
            return answer(stream, &status, &[], b"Refused by the stand-in CDN.").await;
        }
        Some(Fault::Delay(delay)) => tokio::time::sleep(delay).await,
        Some(Fault::IgnoreRange) => range = None,
        _ => {}
    }
    let total = body.len();
    let mut headers = extra.to_vec();
    if !matches!(fault, Some(Fault::IgnoreRange)) {
        headers.push(("Accept-Ranges", "bytes".to_owned()));
    }
    let slice = match range {
        None => body,
        // As the real CDN answers it: nothing but `Content-Length: 0`.
        Some((start, _)) if start >= total => {
            return answer(stream, "416 Range Not Satisfiable", &[], b"").await;
        }
        Some((start, end)) => {
            let end = end.map_or(total - 1, |end| end.min(total - 1));
            headers.push(("Content-Range", format!("bytes {start}-{end}/{total}")));
            &body[start..=end]
        }
    };
    let status = if range.is_some() {
        "206 Partial Content"
    } else {
        "200 OK"
    };
    let part = match fault {
        Some(Fault::Stall { after } | Fault::Cut { after }) => &slice[..after.min(slice.len())],
        _ => return answer(stream, status, &headers, slice).await,
    };
    stream
        .write_all(head(status, &headers, slice.len()).as_bytes())
        .await?;
    stream.write_all(part).await?;
    stream.flush().await?;
    if matches!(fault, Some(Fault::Stall { .. })) {
        std::future::pending::<()>().await;
    }
    // A cut: the connection drops here, the body short of its length.
    Ok(())
}
