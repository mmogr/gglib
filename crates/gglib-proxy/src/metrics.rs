//! In-memory metrics store for the proxy pipeline.
//!
//! [`ContextMetricsStore`] is a fixed-capacity ring buffer that records one
//! [`ContextSnapshot`] per handled `/v1/chat/completions` request. It feeds
//! the `recent_requests` field of [`crate::dashboard::DashboardSnapshot`] —
//! the unified data contract returned by `GET /v1/gglib/proxy/status` and pushed
//! over `GET /v1/gglib/proxy/status/stream`, consumed by both the CLI (`gglib
//! proxy dashboard`) and the web GUI's Proxy Dashboard modal.
//!
//! A snapshot is recorded before its request is forwarded, so what is learnt
//! of the turn afterwards is filed by its sequence number, through the
//! `flag_*` methods. Three of them write onto the snapshot:
//! [`ContextMetricsStore::flag_dialect_residue`],
//! [`ContextMetricsStore::flag_tool_repair`] and
//! [`ContextMetricsStore::flag_generation`], which writes what the turn
//! generated. The others read the snapshot only for its model's name, to
//! count against that model in the ledger.
//!
//! ## Concurrency design
//!
//! [`ContextMetricsStore`] uses `std::sync::Mutex` — not `tokio::sync::Mutex`
//! — so that [`ContextMetricsStore::record`] can be a synchronous `fn`.  This
//! makes it **impossible** to hold the lock across an `.await` point at the
//! type level.  The critical section inside `record` is three lines: push,
//! conditional pop, done.  There is no I/O or allocation inside the lock.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use gglib_core::domain::defects::LoopGuardTrip;
use gglib_core::domain::figures::{image_cost_words, tokens_per_second};
use gglib_core::domain::{Intervention, InterventionKind};

use crate::generation::TurnGeneration;

// =============================================================================
// Constants
// =============================================================================

/// Maximum number of [`ContextSnapshot`] entries retained in the ring buffer.
/// When the buffer is full the oldest entry is discarded to make room.
const MAX_SNAPSHOTS: usize = 50;

// =============================================================================
// ContextSnapshot
// =============================================================================

/// A single per-request observation recorded after the truncation pass.
#[expect(
    clippy::struct_excessive_bools,
    reason = "a record the dashboard reads, whose bools are separate per-request flags, \
              some of them back-patched on their own after the response"
)]
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
pub struct ContextSnapshot {
    /// Name of the model that was targeted by the request.
    pub model_name: String,
    /// Approximate payload size in bytes before any truncation.
    pub payload_chars_before: usize,
    /// Approximate payload size in bytes after truncation.  Equal to
    /// `payload_chars_before` when no changes were made.
    pub payload_chars_after: usize,
    /// Number of messages whose content was replaced with the truncation
    /// placeholder.
    pub messages_truncated: usize,
    /// `true` when the hard-abort budget check triggered and an HTTP 400 was
    /// returned to the client instead of forwarding the request.
    pub was_clamped: bool,
    /// How many images the request carries, over every message: counted on
    /// the body sent on to the model, after trimming, and on the body as it
    /// arrived for a request refused as longer than the context. Zero on a
    /// run the loop guard ended.
    pub images: usize,
    /// The prompt tokens those images were estimated at: the sum of
    /// `gglib_core::request_pipeline::image_url_tokens` over them, which is
    /// what the context budget counted them at.
    pub image_tokens: usize,
    /// `usage.prompt_tokens` as the upstream reported it: the whole prompt,
    /// text, template and images together. `None` until the turn's usage is
    /// read, when [`ContextMetricsStore::flag_prompt_tokens`] writes it, and
    /// on a turn that ended without one being read.
    ///
    /// Streamed: from the first generation's `Usage` frame. Non-streaming:
    /// from the first answer's body. A re-issue's count is not read.
    pub prompt_tokens: Option<u32>,
    /// What the images cost, in the words every surface shows
    /// (`gglib_core::domain::figures::image_cost_words`): the images and
    /// their estimate, then the prompt tokens once they are written. `None`
    /// with no image. The store writes it where the request is recorded and
    /// again when its prompt tokens land; a value a caller passes is replaced.
    pub image_words: Option<String>,
    /// `true` when dialect residue — tool-call markup llama-server left
    /// unparsed — reached this request's client-visible output (see
    /// `gglib_core::normalize::residue`). Back-patched after the response
    /// streams via [`ContextMetricsStore::flag_dialect_residue`].
    pub dialect_residue: bool,
    /// `true` when this turn's tool call failed schema validation and a
    /// re-issue under `required` produced a conformant one.
    /// Back-patched after the response streams via
    /// [`ContextMetricsStore::flag_tool_repair`].
    pub tool_repaired: bool,
    /// `usage.completion_tokens` as the upstream reported it.
    ///
    /// This and the five fields after it are what the turn generated. They
    /// keep their defaults until the turn is over, when
    /// [`ContextMetricsStore::flag_generation`] writes them. They stay at
    /// their defaults on any turn that ended before an answer was read, for
    /// example one never forwarded, one whose upstream answered with an error
    /// status, or one whose upstream could not be reached or did not answer
    /// in time.
    ///
    /// Streamed: from the turn's `Usage` frame, and `None` when the turn ended
    /// without one being read. Non-streaming: from the body the client is
    /// answered with, and `None` when it carries none.
    ///
    /// A turn whose tool call is re-issued generates twice. Streamed, this is
    /// the first generation's count, because the re-issue's answer is read
    /// only for its tool calls. Non-streaming, it is the count in whichever of
    /// the two bodies the client is answered with.
    pub completion_tokens: Option<u32>,
    /// Characters of reasoning, counted as Unicode scalar values, not bytes.
    ///
    /// Streamed: summed over every reasoning delta read from the upstream,
    /// the first generation's only on a re-issued turn. Non-streaming: the
    /// length of the first choice's `message.reasoning_content` in the body
    /// the client is answered with. Zero when there was none.
    pub reasoning_chars: usize,
    /// Tool calls queued for the client.
    ///
    /// Streamed: the distinct call indices among the tool-call frames queued
    /// for the client. Calls are told apart by the `index` their frames carry
    /// on the wire. A call split over many fragments counts once; a call
    /// withheld for repair counts when its frames are released, not when they
    /// are held; and when a re-issue's calls replace the originals, the
    /// replacements are the ones counted. Non-streaming: the length of the
    /// first choice's `message.tool_calls` in the body the client is answered
    /// with. Zero when there was none.
    pub tool_calls: u32,
    /// The `finish_reason` the turn ended with.
    ///
    /// Streamed: the one on the turn's `Done` event, the first generation's on
    /// a re-issued turn, and `None` when no `Done` was read or it carried
    /// none. Non-streaming: the first choice's, in the body the client is
    /// answered with.
    pub finish_reason: Option<String>,
    /// Milliseconds between the first and the last generated token the
    /// upstream streamed. A token is a text, reasoning or tool-call delta,
    /// timed as its event is read from the upstream.
    ///
    /// Prefill progress, the usage frame, the turn's finish and an error
    /// frame are not tokens. The wait before the first token is not in the
    /// figure, and neither is a tool call's re-issue. `Some(0)` when the
    /// upstream streamed one token. `None` when it streamed none, and on
    /// every non-streaming turn: that body arrives whole, so there are no
    /// tokens to time.
    #[cfg_attr(feature = "ts-bindings", ts(type = "number | null"))]
    pub generation_ms: Option<u64>,
    /// Tokens written per second of writing: `completion_tokens` over
    /// `generation_ms` (`gglib_core::domain::figures::tokens_per_second`),
    /// written with them. `None` without both, and with no time writing:
    /// a turn of one token, and every non-streaming turn.
    pub tokens_per_second: Option<f64>,
    /// The detector that made the pre-dispatch loop guard act on this request
    /// — forward it with a note, or end the run (see `loop_guard`) — or
    /// `None`.
    pub loop_guard_trip: Option<LoopGuardTrip>,
    /// `true` when the loop guard ended this request's run itself: the same
    /// run tripped again after its note, so the proxy
    /// answered with a finished assistant message instead of forwarding it
    /// (ADR 0021). `loop_guard_trip` names the detector.
    pub loop_guard_ended: bool,
    /// Unix timestamp (seconds since epoch) at which this snapshot was recorded.
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    pub recorded_at_secs: u64,
    /// What gglib did to this request, each with its word, in the order it
    /// was done: filled where the request is recorded, and a repaired tool
    /// call added by [`ContextMetricsStore::flag_tool_repair`] when the
    /// repair lands, which comes after everything else. A repair whose
    /// snapshot was already evicted is lost to this list, the bounded
    /// undercount that flag already accepts.
    pub interventions: Vec<Intervention>,
    /// Per-store sequence number assigned by [`ContextMetricsStore::record`].
    /// Identifies this snapshot for post-stream back-patching; callers pass
    /// `0` and the store overwrites it. Not part of the wire contract.
    ///
    /// `#[serde(skip)]` keeps it off the wire, and ts-rs honours that through
    /// its serde compatibility layer — so it is absent from the binding too,
    /// with no numeric override needed.
    #[serde(skip)]
    pub seq: u64,
}

// =============================================================================
// ContextMetricsStore
// =============================================================================

/// Thread-safe, fixed-capacity ring buffer of recent proxy request snapshots.
///
/// Wrap in `Arc` to share across Axum handler tasks:
///
/// ```rust,ignore
/// let store = Arc::new(ContextMetricsStore::new());
/// ```
pub struct ContextMetricsStore {
    /// Ring buffer of recent snapshots.  Protected by a *synchronous* mutex;
    /// see module documentation for the rationale.
    snapshots: Mutex<VecDeque<ContextSnapshot>>,
    /// Monotonically increasing count of all recorded requests, including
    /// those that were evicted from the ring buffer.
    total_requests: AtomicU64,
    /// Count of requests whose client-visible output carried dialect
    /// residue, including flags for snapshots already evicted from the ring
    /// buffer — eviction must not lose the count.
    dialect_residue_total: AtomicU64,
    /// Count of turns whose tool call failed schema validation and was
    /// re-issued with `tool_choice: "required"`.
    ///
    /// Counted whether or not the re-issue worked. An attempt is evidence
    /// that this model's `auto` path is unconstrained — the per-model
    /// grammar-presence signal ADR 0002 left with no runtime source, readable
    /// today only from a `--verbose` llama-server log.
    tool_repairs_attempted: AtomicU64,
    /// Of those, the ones that produced a conformant call.
    ///
    /// Tracked separately because the ratio is the interesting number: a high
    /// attempt rate with a low success rate means `required` is not fixing
    /// what this model gets wrong, which is a different problem from an
    /// unconstrained `auto` path.
    tool_repairs_succeeded: AtomicU64,
    /// The process-lifetime per-model defect ledger, when one was injected.
    ///
    /// Every signal the ledger wants already passes through this store with
    /// the model name attached — `record` sees each request and the loop
    /// guard's trips, `flag_tool_repair` sees each repair — so forwarding
    /// from here reaches all of them with zero call-site changes. `None` in
    /// tests and in any embedding that has no scheduler to read it.
    ledger: Option<std::sync::Arc<gglib_core::domain::defects::ModelDefectLedger>>,
}

impl ContextMetricsStore {
    /// Create a new store with the default ring-buffer capacity
    /// ([`MAX_SNAPSHOTS`]).
    pub fn new() -> Self {
        Self {
            snapshots: Mutex::new(VecDeque::with_capacity(MAX_SNAPSHOTS)),
            total_requests: AtomicU64::new(0),
            dialect_residue_total: AtomicU64::new(0),
            tool_repairs_attempted: AtomicU64::new(0),
            tool_repairs_succeeded: AtomicU64::new(0),
            ledger: None,
        }
    }

    /// Attach the process-lifetime defect ledger; see the field docs.
    #[must_use]
    pub fn with_ledger(
        mut self,
        ledger: std::sync::Arc<gglib_core::domain::defects::ModelDefectLedger>,
    ) -> Self {
        self.ledger = Some(ledger);
        self
    }

    /// Record a new snapshot.
    ///
    /// # Lock discipline
    ///
    /// This method is synchronous (`fn`, not `async fn`).  The mutex is
    /// acquired, the snapshot pushed, the oldest entry popped if the buffer
    /// is over capacity, and the lock dropped — all before returning.  No
    /// work is done inside the critical section that could block or allocate
    /// significantly.  The `total_requests` counter is updated with
    /// `Ordering::Relaxed`; exact ordering relative to concurrent readers is
    /// not required for a monotonic counter.
    /// Returns the snapshot's sequence number, used to back-patch
    /// stream-detected flags via [`Self::flag_dialect_residue`].
    pub fn record(&self, mut snapshot: ContextSnapshot) -> u64 {
        let seq = self.total_requests.fetch_add(1, Ordering::Relaxed);
        snapshot.seq = seq;
        snapshot.image_words = image_cost_words(
            snapshot.images,
            snapshot.image_tokens,
            snapshot.prompt_tokens,
        );

        if let Some(ledger) = &self.ledger {
            if let Some(which) = snapshot.loop_guard_trip {
                ledger.record_loop_guard_trip(&snapshot.model_name, which);
            } else {
                ledger.record_request(&snapshot.model_name);
            }
        }

        let mut guard = self
            .snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.push_back(snapshot);
        if guard.len() > MAX_SNAPSHOTS {
            guard.pop_front();
        }
        // `guard` drops here — lock released.
        seq
    }

    /// Mark the snapshot recorded with `seq` as having leaked dialect
    /// residue into client-visible output.
    ///
    /// The total counter bumps unconditionally; the per-snapshot flag is
    /// best-effort within the ring buffer's window — a snapshot already
    /// evicted (50+ requests later) still counts, it just cannot be shown
    /// in the recent-request list.
    pub fn flag_dialect_residue(&self, seq: u64) {
        self.dialect_residue_total.fetch_add(1, Ordering::Relaxed);
        let mut guard = self
            .snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(snapshot) = guard.iter_mut().find(|s| s.seq == seq) {
            snapshot.dialect_residue = true;
            // Also per model: attribution is the whole point, since residue
            // is a property of one model's dialect, not of traffic.
            if let Some(ledger) = &self.ledger {
                ledger.record_dialect_residue(&snapshot.model_name);
            }
        }
    }

    /// Total requests flagged for dialect residue, eviction-safe.
    pub fn dialect_residue_total(&self) -> u64 {
        self.dialect_residue_total.load(Ordering::Relaxed)
    }

    /// Record one tool-call repair attempt and whether it worked.
    ///
    /// Back-patches the per-snapshot flag the same best-effort way
    /// [`Self::flag_dialect_residue`] does: the totals are exact, the flag is
    /// visible only while the snapshot remains in the ring buffer.
    pub fn flag_tool_repair(&self, seq: u64, succeeded: bool) {
        self.tool_repairs_attempted.fetch_add(1, Ordering::Relaxed);
        if succeeded {
            self.tool_repairs_succeeded.fetch_add(1, Ordering::Relaxed);
        }
        let mut guard = self
            .snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(snapshot) = guard.iter_mut().find(|s| s.seq == seq) {
            snapshot.tool_repaired = succeeded;
            if succeeded {
                snapshot
                    .interventions
                    .push(Intervention::new(InterventionKind::RepairedToolCall));
            }
            // The ring row still knows its model; a repair whose snapshot
            // was already evicted keeps the fleet counter above but is lost
            // to the per-model ledger — a bounded, bias-free undercount on
            // exactly the busiest traffic, noted in the ledger's docs.
            if let Some(ledger) = &self.ledger {
                ledger.record_repair(&snapshot.model_name, succeeded);
            }
        }
    }

    /// Count one upstream mid-stream failure against `seq`'s model.
    ///
    /// Unlike its two siblings above this keeps no fleet-wide total, because
    /// one already exists: `UpstreamHealth` counts every upstream death for
    /// the dashboard. What is missing there, and supplied here, is *which
    /// model* died — a fleet counter cannot tell a single sick model from a
    /// sick server.
    ///
    /// The ring row is consulted only for its model name, so an event whose
    /// snapshot was already evicted is lost to the per-model ledger. That is
    /// the same bounded, bias-free undercount [`Self::flag_tool_repair`]
    /// accepts, on exactly the busiest traffic.
    pub fn flag_stream_error(&self, seq: u64) {
        let guard = self
            .snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(snapshot) = guard.iter().find(|s| s.seq == seq)
            && let Some(ledger) = &self.ledger
        {
            ledger.record_stream_error(&snapshot.model_name);
        }
    }

    /// Count one generation cut off at the token ceiling against `seq`'s model.
    pub fn flag_truncated_generation(&self, seq: u64) {
        self.with_model(seq, |ledger, model| {
            ledger.record_truncated_generation(model);
        });
    }

    /// Count one turn that produced nothing client-renderable.
    ///
    /// `reasoning_only` distinguishes a model that stranded its whole answer
    /// in `reasoning_content` from one that produced nothing at all.
    pub fn flag_empty_response(&self, seq: u64, reasoning_only: bool) {
        self.with_model(seq, |ledger, model| {
            ledger.record_empty_response(model, reasoning_only);
        });
    }

    /// Count one turn whose tool call could not be validated at all.
    pub fn flag_unvalidatable_schema(&self, seq: u64) {
        self.with_model(seq, |ledger, model| {
            ledger.record_unvalidatable_schema(model);
        });
    }

    /// Write what the turn recorded with `seq` generated onto its snapshot.
    ///
    /// Does nothing when that snapshot has left the ring buffer. It counts
    /// nothing: no total, and nothing in the ledger.
    pub fn flag_generation(&self, seq: u64, generation: TurnGeneration) {
        let mut guard = self
            .snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(snapshot) = guard.iter_mut().find(|s| s.seq == seq) {
            snapshot.completion_tokens = generation.completion_tokens;
            snapshot.reasoning_chars = generation.reasoning_chars;
            snapshot.tool_calls = generation.tool_calls;
            snapshot.finish_reason = generation.finish_reason;
            snapshot.generation_ms = generation.generation_ms;
            snapshot.tokens_per_second =
                tokens_per_second(generation.completion_tokens, generation.generation_ms);
        }
    }

    /// Write the prompt tokens the upstream counted for the request recorded
    /// with `seq` onto its snapshot, and say its images' cost again with
    /// them.
    ///
    /// Does nothing when that snapshot has left the ring buffer. It counts
    /// nothing: no total, and nothing in the ledger.
    pub fn flag_prompt_tokens(&self, seq: u64, prompt_tokens: u32) {
        let mut guard = self
            .snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(snapshot) = guard.iter_mut().find(|s| s.seq == seq) {
            snapshot.prompt_tokens = Some(prompt_tokens);
            snapshot.image_words =
                image_cost_words(snapshot.images, snapshot.image_tokens, Some(prompt_tokens));
        }
    }

    /// Look up `seq`'s model name and hand it to the ledger.
    ///
    /// The ring row is consulted only for its model name, so an event whose
    /// snapshot was already evicted is lost to the per-model ledger — the
    /// same bounded, bias-free undercount [`Self::flag_tool_repair`] accepts,
    /// falling on exactly the busiest traffic.
    fn with_model(
        &self,
        seq: u64,
        record: impl FnOnce(&gglib_core::domain::defects::ModelDefectLedger, &str),
    ) {
        let guard = self
            .snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(snapshot) = guard.iter().find(|s| s.seq == seq)
            && let Some(ledger) = &self.ledger
        {
            record(ledger, &snapshot.model_name);
        }
    }

    /// Record that one turn repeated a call and got an equal result back.
    ///
    /// Goes straight to the ledger by model name rather than through
    /// [`Self::with_model`]: the loop guard runs before admission, so no
    /// snapshot — and therefore no `seq` — exists yet, and a request that
    /// passes the guard is not recorded until it reaches the forwarder.
    /// Waiting for either would drop the observation on exactly the requests
    /// that carry it.
    pub fn record_identical_result_repeat(&self, model: &str) {
        if let Some(ledger) = &self.ledger {
            ledger.record_identical_result_repeat(model);
        }
    }

    /// Record that one turn repeated a batch, got a different answer, and was
    /// let through on that basis — the reading ADR 0010's kill criteria use.
    pub fn record_repeat_rescued(&self, model: &str) {
        if let Some(ledger) = &self.ledger {
            ledger.record_repeat_rescued(model);
        }
    }

    /// Record that one turn repeated a call whose results could not be
    /// compared — the reading that makes a zero above interpretable.
    pub fn record_repeat_not_evaluated(&self, model: &str) {
        if let Some(ledger) = &self.ledger {
            ledger.record_repeat_not_evaluated(model);
        }
    }

    /// Record that a person wrapped up the thinking of a reply from `model`:
    /// llama-server took their press. Straight to the ledger, as a guard's
    /// observation is: a press is no request, and has no snapshot.
    pub fn record_thinking_wrapped_up(&self, model: &str) {
        if let Some(ledger) = &self.ledger {
            ledger.record_thinking_wrapped_up(model);
        }
    }

    /// Per-model defect counts, for the dashboard.
    ///
    /// Empty when no ledger is wired (the proxy can run without one).
    #[must_use]
    pub fn defect_counts(
        &self,
    ) -> std::collections::HashMap<String, gglib_core::domain::defects::ModelDefectCounts> {
        self.ledger
            .as_ref()
            .map(|ledger| ledger.snapshot())
            .unwrap_or_default()
    }

    /// Total tool-call repairs attempted, eviction-safe.
    pub fn tool_repairs_attempted(&self) -> u64 {
        self.tool_repairs_attempted.load(Ordering::Relaxed)
    }

    /// Total tool-call repairs that produced a conformant call.
    pub fn tool_repairs_succeeded(&self) -> u64 {
        self.tool_repairs_succeeded.load(Ordering::Relaxed)
    }

    /// Return up to `n` of the most recent snapshots in chronological order
    /// (oldest first within the returned slice).
    ///
    /// If the buffer contains fewer than `n` entries all of them are returned.
    pub fn recent(&self, n: usize) -> Vec<ContextSnapshot> {
        let guard = self
            .snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let len = guard.len();
        let skip = len.saturating_sub(n);
        guard.iter().skip(skip).cloned().collect()
    }

    /// Total number of requests recorded since the store was created,
    /// including those that have been evicted from the ring buffer.
    pub fn total_requests(&self) -> u64 {
        self.total_requests.load(Ordering::Relaxed)
    }
}

impl Default for ContextMetricsStore {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[path = "metrics_tests.rs"]
mod tests;
