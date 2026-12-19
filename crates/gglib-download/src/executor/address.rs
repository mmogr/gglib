//! Where a file's bytes are.
//!
//! The Hub answers a large file's `resolve/` address with a `302` to a
//! signed address on its CDN, another origin, good for an hour and
//! different on every answer, carrying the file's SHA-256 in
//! `X-Linked-Etag` and its size in `X-Linked-Size`. An [`Address`] walks
//! the redirects once, remembers that address, and sends every later
//! request of the download straight to it: no token, no `RateLimit` header
//! noted (the CDN's answers are not the Hub's), and no wait at the Hub's
//! gate. An address that has lapsed (a `401` or `403` from it) is looked up
//! again, and asked once more. However many callers meet the lapse
//! together, the lookup is tried once: the others take the address it
//! found, or, when it found none, are refused.
//!
//! A transfer that may ask for ranges ([`Address::find`]) learns where the
//! file is from the same walk that would answer one connection: a file on
//! the asked origin is answered there, and one on another is remembered
//! with nothing sent to it, so no file is looked up twice.
//!
//! A redirect that stays on the asked origin (scheme, host and port), as
//! the Hub's own answer for a small file does, is followed, and walked
//! again on every request: nothing is remembered for it.

use reqwest::header::{AUTHORIZATION, LOCATION, RANGE};
use reqwest::{Client, Response, StatusCode, Url};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use super::limited::{self, Limited};
use super::native::{NativeDownload, NativeError, describe, expected_digest, refuse_other_bytes};
use gglib_core::hub_limit::HubGate;

/// Redirect hops to follow before giving up.
const MAX_REDIRECTS: usize = 10;

/// The size the Hub gives for the file on the redirect to its CDN.
const X_LINKED_SIZE: &str = "x-linked-size";

/// Where one download's bytes are, asked for once and remembered across
/// its connections. Every method takes `&self`, so several requests of the
/// same download can share it at once.
pub(super) struct Address<'a> {
    client: &'a Client,
    req: &'a NativeDownload<'a>,
    gate: &'a HubGate,
    held: Mutex<Held>,
}

/// The remembered address, and a count that moves on each time one is
/// remembered or a lapsed one is looked up again, found or not.
#[derive(Default)]
struct Held {
    there: Option<Located>,
    generation: u64,
}

/// A file found on another origin than the one asked.
#[derive(Clone, Debug)]
pub(super) struct Located {
    /// The signed address the bytes are read from.
    pub(super) url: Url,
    /// The file's SHA-256, from the walk's `X-Linked-Etag`.
    pub(super) digest: Option<String>,
    /// The file's size, from the walk's `X-Linked-Size`.
    pub(super) size: Option<u64>,
}

/// An answer with the bytes, or the refusal that ends the request.
pub(super) struct Answer {
    pub(super) response: Response,
    /// The file's SHA-256 as the walk that found this answer gave it.
    pub(super) digest: Option<String>,
    /// The file's size as the Hub gave it, for an answer from another
    /// origin; `None` on the asked one, whose answer says its own size.
    pub(super) size: Option<u64>,
}

/// Where the file's bytes are: where a walk ended, or the address
/// remembered.
pub(super) enum Found {
    /// On the asked origin, with this answer.
    Here(Answer),
    /// At an address on another origin, which no request has been sent to.
    There(Located),
}

impl<'a> Address<'a> {
    pub(super) fn new(client: &'a Client, req: &'a NativeDownload<'a>, gate: &'a HubGate) -> Self {
        Self {
            client,
            req,
            gate,
            held: Mutex::default(),
        }
    }

    /// Wait at the Hub's gate when the next request walks from the asked
    /// address; return at once when it goes to a remembered one.
    pub(super) async fn admit(&self) -> Result<(), NativeError> {
        if self.held.lock().await.there.is_some() {
            return Ok(());
        }
        Limited::admit(self.req, self.gate).await
    }

    /// Where the file's bytes are, for a transfer that decides by it
    /// whether to ask for ranges: the remembered address, with nothing
    /// sent; else, walking from the asked address for the file from byte
    /// `from`, the asked origin's own answer, for one connection to read,
    /// or the address on another origin the walk ends at, remembered, with
    /// nothing sent to it yet.
    pub(super) async fn find(&self, from: u64) -> Result<Found, NativeError> {
        let mut held = self.held.lock().await;
        if let Some(there) = held.there.clone() {
            return Ok(Found::There(there));
        }
        let found = self.walk(from_byte(from).as_deref()).await;
        if let Ok(Found::There(there)) = &found {
            held.remember(there.clone());
        }
        drop(held);
        found
    }

    /// The file from byte `from` (all of it from 0), for one connection:
    /// from the remembered address when there is one, else walking from the
    /// asked address.
    pub(super) async fn open(&self, from: u64) -> Result<Answer, NativeError> {
        let range = from_byte(from);
        let range = range.as_deref();
        let mut held = self.held.lock().await;
        let Some(there) = held.there.clone() else {
            let walked = self.walk(range).await;
            return match walked? {
                Found::Here(answer) => Ok(answer),
                Found::There(there) => {
                    held.remember(there.clone());
                    drop(held);
                    self.fetch(&there, range).await
                }
            };
        };
        let generation = held.generation;
        drop(held);
        self.ask_remembered(&there, generation, range).await
    }

    /// Bytes `first` to `last` of the file, both included, from the
    /// remembered address: refused, with nothing sent, when none is.
    /// Several callers may ask at once; a lapse among them is looked up
    /// once.
    pub(super) async fn range(&self, first: u64, last: u64) -> Result<Answer, NativeError> {
        let (there, generation) = {
            let held = self.held.lock().await;
            let Some(there) = held.there.clone() else {
                return Err(NativeError::Network(
                    "the file's address on another origin is not known".to_string(),
                ));
            };
            (there, held.generation)
        };
        let range = format!("bytes={first}-{last}");
        self.ask_remembered(&there, generation, Some(&range)).await
    }

    /// Ask `there`, remembered at `generation`, for `range`; when it has
    /// lapsed, look it up again and ask the fresh address once.
    async fn ask_remembered(
        &self,
        there: &Located,
        generation: u64,
        range: Option<&str>,
    ) -> Result<Answer, NativeError> {
        let answer = self.fetch(there, range).await?;
        if !lapsed(answer.response.status()) {
            return Ok(answer);
        }
        drop(answer);
        match self.relocate(generation, range).await? {
            Found::Here(answer) => Ok(answer),
            Found::There(fresh) => self.fetch(&fresh, range).await,
        }
    }

    /// The address remembered at `generation` has lapsed. Forget it and
    /// walk again, unless another caller has tried since: then the address
    /// its walk found is the fresh one, and when it found none this caller
    /// is refused rather than walking again.
    async fn relocate(&self, generation: u64, range: Option<&str>) -> Result<Found, NativeError> {
        let mut held = self.held.lock().await;
        if held.generation != generation {
            return held.there.clone().map(Found::There).ok_or_else(|| {
                NativeError::Network(
                    "the file's address lapsed and could not be looked up again".to_string(),
                )
            });
        }
        held.there = None;
        held.generation += 1;
        let walked = self.walk(range).await;
        if let Ok(Found::There(there)) = &walked {
            held.there = Some(there.clone());
        }
        drop(held);
        walked
    }

    /// Walk the redirects from the asked address, after waiting at the
    /// Hub's gate, until an answer on the asked origin or a `Location` on
    /// another.
    ///
    /// Every hop is on the asked origin, so each carries the token, and has
    /// its `RateLimit` header noted in the gate; a refusal for the rate limit
    /// (429) ends the walk in [`NativeError::RateLimited`]. The digest is
    /// the first `X-Linked-Etag` a hop gives: never the other origin's
    /// `ETag`, nor anything in its address, which name a Xet hash. One that
    /// is not the download's own SHA-256 ends the walk in
    /// [`NativeError::OtherBytes`], with nothing asked of the other origin.
    ///
    /// Redirects are followed here rather than by `reqwest` because the
    /// digest lives on the hop that automatic following would consume.
    async fn walk(&self, range: Option<&str>) -> Result<Found, NativeError> {
        let req = self.req;
        Limited::admit(req, self.gate).await?;
        let mut url = Url::parse(req.url)
            .map_err(|e| NativeError::Refused(format!("invalid URL {}: {e}", req.url)))?;
        let origin = url.origin();
        let asked = url.path().to_owned();
        let mut digest: Option<String> = None;
        let mut size: Option<u64> = None;

        for _ in 0..MAX_REDIRECTS {
            let mut request = self.client.get(url.clone());
            // The token authenticates us to the Hub alone: an address on
            // another origin is signed, and is never sent it.
            if let Some(token) = req.token {
                request = request.header(AUTHORIZATION, format!("Bearer {token}"));
            }
            let response = self.send(request, range).await?;
            if let Some(refused) = limited::heard(self.gate, &response, &asked) {
                return Err(NativeError::RateLimited(refused));
            }
            if digest.is_none() {
                digest = expected_digest(response.headers());
                // The Hub names other bytes than the download's own: no
                // byte of them is taken.
                refuse_other_bytes(req, digest.as_deref())?;
            }
            if size.is_none() {
                size = linked_size(&response);
            }
            if !response.status().is_redirection() {
                return Ok(Found::Here(Answer {
                    response,
                    digest,
                    size: None,
                }));
            }
            url = next_hop(&url, &response)?;
            if url.origin() != origin {
                return Ok(Found::There(Located { url, digest, size }));
            }
        }

        Err(NativeError::TooManyRedirects(req.url.to_string()))
    }

    /// Ask `there` for `range`, with no token, following any redirect it
    /// answers. Its answers are not the Hub's: no `RateLimit` header is
    /// noted, and a 429 ends the request in [`NativeError::Busy`], which the
    /// download reconnects after, as after a lost connection, on its first
    /// connection too.
    async fn fetch(&self, there: &Located, range: Option<&str>) -> Result<Answer, NativeError> {
        let mut url = there.url.clone();
        for _ in 0..MAX_REDIRECTS {
            let response = self.send(self.client.get(url.clone()), range).await?;
            let status = response.status();
            if status == StatusCode::TOO_MANY_REQUESTS {
                let host = url.host_str().unwrap_or("the server");
                return Err(NativeError::Busy(format!(
                    "{host} refused the request ({})",
                    status.as_u16()
                )));
            }
            if !status.is_redirection() {
                return Ok(Answer {
                    response,
                    digest: there.digest.clone(),
                    size: there.size,
                });
            }
            url = next_hop(&url, &response)?;
        }
        Err(NativeError::TooManyRedirects(self.req.url.to_string()))
    }

    /// Send `request` with `range`, bounded by the quiet time and the
    /// download's cancel.
    async fn send(
        &self,
        request: reqwest::RequestBuilder,
        range: Option<&str>,
    ) -> Result<Response, NativeError> {
        let mut request = request.header("User-Agent", "gglib");
        if let Some(range) = range {
            request = request.header(RANGE, range);
        }
        send_unless_cancelled(request, self.req.cancel.as_ref(), self.req.stall_after).await
    }
}

impl Held {
    fn remember(&mut self, there: Located) {
        self.there = Some(there);
        self.generation += 1;
    }
}

/// The `Range` that asks for the file from byte `from`: none from 0.
fn from_byte(from: u64) -> Option<String> {
    (from > 0).then(|| format!("bytes={from}-"))
}

/// A signed address answers this when it has lapsed. The Hub's own origin
/// answers it for a repository the token cannot read, which is no lapse.
fn lapsed(status: StatusCode) -> bool {
    status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN
}

/// The size the Hub gives for the file on `response`, when it gives one.
fn linked_size(response: &Response) -> Option<u64> {
    response
        .headers()
        .get(X_LINKED_SIZE)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Where the redirect `response` to a request for `url` points.
fn next_hop(url: &Url, response: &Response) -> Result<Url, NativeError> {
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| NativeError::Refused(format!("redirect from {url} carried no Location")))?;
    url.join(location)
        .map_err(|e| NativeError::Refused(format!("bad redirect target {location}: {e}")))
}

/// Send `request`, unless `cancel` fires first or the server answers
/// nothing for `stall_after`. A cancel while the server is still
/// deciding what to answer is then as prompt as one mid-transfer, and
/// nothing is on disk yet to flush.
async fn send_unless_cancelled(
    request: reqwest::RequestBuilder,
    cancel: Option<&CancellationToken>,
    stall_after: std::time::Duration,
) -> Result<Response, NativeError> {
    let send = async {
        // A connection that does not open fails by the client's own error,
        // its connect timeout running out before this clock does: only a
        // server that opened and then said nothing is quiet.
        tokio::time::timeout(stall_after, request.send())
            .await
            .map_err(|_| NativeError::Quiet(stall_after))?
            .map_err(|e| NativeError::Network(describe(&e)))
    };
    let Some(cancel) = cancel else {
        return send.await;
    };
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(NativeError::Cancelled),
        response = send => response,
    }
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
