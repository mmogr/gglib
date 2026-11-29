//! One run: its status, its log, and the signal its readers wait on.
//!
//! The log is a vector read by index, and a reader is woken by a `watch`
//! whose value is only a version. A reader that falls behind reads the
//! vector from where it was, so no reader ever misses an event, which a
//! broadcast channel would not promise.
//!
//! Beside the log the cell keeps a run's latest preview frame, which is never
//! logged: it is tens of kilobytes, only the newest matters, and a saved
//! reply must never hold one. Setting it wakes readers through the same
//! `watch` as a frame, so a reader waits on one signal and the
//! mark-then-read order that keeps it from missing a frame keeps it from
//! missing a preview too; a second channel would need its own.
//!
//! The run's thinking line is kept the same way, in a slot of its own: never
//! logged, only the newest, and forgotten under the lock that logs the frame
//! that ends its stretch of thinking, so no reader is handed a line after
//! that frame.
//!
//! Beside it the cell keeps whether a stretch of thinking is live, from the
//! first piece of thinking to that same frame, and the completion id of the
//! newest frame read: what a press that ends the thinking names.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gglib_core::domain::runs::{RunError, RunFrames, RunInfo, RunKind, RunStatus};
use gglib_core::ports::RunScope;
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

use super::Clock;

/// The most a run's log may hold, in bytes of frame text.
pub(super) const LOG_LIMIT: usize = 8 * 1024 * 1024;

/// An ended run is dropped this long after a reader of its own scope read it
/// to the end.
pub(super) const KEEP_AFTER_READ_MS: u64 = 10 * 60 * 1000;

/// An ended run is dropped this long after it ended, read or not.
pub(super) const KEEP_AFTER_END_MS: u64 = 24 * 60 * 60 * 1000;

/// The log refused a frame: the run has ended, and the executor should stop.
#[derive(Debug)]
pub struct Stopped;

/// What a run is, fixed when it is created.
pub struct RunSpec {
    /// What it produces.
    pub kind: RunKind,
    /// The model it is sent to, when one is named.
    pub model: Option<String>,
    /// The saved conversation its transcript is written to, if any.
    pub conversation_id: Option<i64>,
    /// Whether a press can end its thinking: a llama-server serves its model
    /// through an endpoint that takes the press. Asked without it, a run
    /// sends nothing.
    pub can_wrap_up: bool,
}

/// What a reader at `cursor` should do next.
pub(super) enum Step {
    /// Frames after the cursor, in order.
    Frames(Vec<Arc<str>>),
    /// Every frame is read and the run has ended.
    End(RunInfo),
    /// The run is gone; end without an `End`.
    Dropped,
    /// Nothing new yet. Carries the run's preview and thinking line, when
    /// it has them, for a reader that has caught up.
    Wait {
        preview: Option<Preview>,
        thinking: Option<Thinking>,
    },
}

/// A run's latest preview frame: which set it was, the tool call it belongs
/// to, and its JSON.
#[derive(Clone)]
pub(super) struct Preview {
    /// Counts sets from 1, so a reader can tell a new frame from one it sent.
    pub(super) version: u64,
    pub(super) tool_call_id: Arc<str>,
    pub(super) data: Arc<str>,
}

/// Where the reply's thinking stands, for a press that would end it: whether
/// a stretch is live, the reply it is in, and the press made in it.
#[derive(Default)]
struct Stretch {
    /// Thinking text has arrived and no frame starting answer text or a
    /// tool call has been logged since.
    live: bool,
    /// Counts stretches from 1, so a press's answer is matched to the
    /// stretch it was sent in.
    number: u64,
    /// The completion id of the newest frame read: llama-server's id for the
    /// reply being written.
    reply: Option<Arc<str>>,
    /// The press made in this stretch.
    press: Press,
}

/// Where a stretch's press stands.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Press {
    /// None, or one that was not taken: a press may be sent.
    #[default]
    Open,
    /// Asked for, not yet sent.
    Asked,
    /// Sent, not yet answered.
    Sent,
    /// Taken: the stretch is pressed, and another press sends nothing.
    Taken,
}

/// A press the run is to send: the reply it names, and the stretch it was
/// asked in.
pub(super) struct Asked {
    pub(super) reply: Arc<str>,
    pub(super) stretch: u64,
}

/// A run's latest thinking line: which set it was, and its JSON.
#[derive(Clone)]
pub(super) struct Thinking {
    /// Counts sets from 1, so a reader can tell a new line from one it sent.
    pub(super) version: u64,
    pub(super) data: Arc<str>,
}

struct State {
    info: RunInfo,
    frames: Vec<Arc<str>>,
    bytes: usize,
    dropped: bool,
    read_to_end_at_ms: Option<u64>,
    /// Whether what follows a run's end (saving its reply) is done. Until
    /// then the run is shown as still going, to every reader, so the one
    /// ending anyone sees is the final one.
    settled: bool,
    /// Whether an end handler follows the end; without one, a run is
    /// settled the moment it ends.
    awaits_end: bool,
    /// The latest preview frame, never in `frames`.
    preview: Option<Preview>,
    /// How many previews have been set.
    previews: u64,
    /// The latest thinking line, never in `frames`.
    thinking: Option<Thinking>,
    /// How many thinking lines have been set.
    thinkings: u64,
    /// Where the thinking stands, for a press that would end it.
    stretch: Stretch,
}

pub(super) struct RunCell {
    pub(super) id: String,
    pub(super) scope: RunScope,
    /// Creation order, for "oldest" and "newest" among runs created in the
    /// same millisecond.
    pub(super) order: u64,
    pub(super) cancel: CancellationToken,
    /// Wakes the run's work when a press is asked for: a signal of its own,
    /// never the cancellation token, since a press ends no run.
    wrap_up: Notify,
    state: Mutex<State>,
    changed: watch::Sender<u64>,
    clock: Clock,
}

impl RunCell {
    pub(super) fn new(
        id: &str,
        scope: RunScope,
        order: u64,
        spec: RunSpec,
        awaits_end: bool,
        clock: Clock,
    ) -> Self {
        let info = RunInfo {
            id: id.to_owned(),
            kind: spec.kind,
            status: RunStatus::Queued,
            model: spec.model,
            device: scope.device().map(str::to_owned),
            created_at_ms: clock(),
            finished_at_ms: None,
            conversation_id: spec.conversation_id,
            last_seq: 0,
            error: None,
            // An agent run logs the loop's events; a chat run logs `OpenAI`
            // chunks unless it is started with builtins (`agent_frames`).
            frames: match spec.kind {
                RunKind::Agent => RunFrames::Agent,
                RunKind::Chat => RunFrames::Openai,
            },
            can_wrap_up: spec.can_wrap_up,
        };
        Self {
            id: id.to_owned(),
            scope,
            order,
            cancel: CancellationToken::new(),
            wrap_up: Notify::new(),
            state: Mutex::new(State {
                info,
                frames: Vec::new(),
                bytes: 0,
                dropped: false,
                read_to_end_at_ms: None,
                settled: false,
                awaits_end,
                preview: None,
                previews: 0,
                thinking: None,
                thinkings: 0,
                stretch: Stretch::default(),
            }),
            changed: watch::Sender::new(0),
            clock,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self) {
        self.changed.send_modify(|v| *v = v.wrapping_add(1));
    }

    pub(super) fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// The run as every reader is shown it: an ended run whose end is not
    /// yet handled is still `in_progress`.
    pub(super) fn info(&self) -> RunInfo {
        Self::shown(&self.lock())
    }

    /// The run as it ended, before its end is handled: what the handler
    /// is given.
    pub(super) fn ending(&self) -> RunInfo {
        self.lock().info.clone()
    }

    fn shown(state: &State) -> RunInfo {
        let mut info = state.info.clone();
        if info.status.is_terminal() && !state.settled {
            info.status = RunStatus::InProgress;
            info.finished_at_ms = None;
            info.error = None;
        }
        info
    }

    /// Every frame logged, for what reads the whole log once it has ended.
    pub(super) fn frames(&self) -> Vec<Arc<str>> {
        self.lock().frames.clone()
    }

    /// The log's size in bytes, for the line that says a run ended.
    pub(super) fn bytes(&self) -> usize {
        self.lock().bytes
    }

    /// Ended, and its end handled: nothing about it will change.
    pub(super) fn is_ended(&self) -> bool {
        let state = self.lock();
        state.settled && state.info.status.is_terminal()
    }

    /// The end is handled; `failure`, when handling it failed, makes the
    /// run `failed` whatever it ended as. Readers are given the end now.
    /// Once settled, a run's ending never changes.
    pub(super) fn settle(&self, failure: Option<RunError>) {
        let mut state = self.lock();
        if state.settled {
            return;
        }
        if let Some(error) = failure {
            state.info.status = RunStatus::Failed;
            state.info.error = Some(error);
        }
        state.settled = true;
        drop(state);
        self.wake();
    }

    /// The upstream answered: `queued` becomes `in_progress`.
    pub(crate) fn started(&self) {
        let mut state = self.lock();
        if state.info.status == RunStatus::Queued {
            state.info.status = RunStatus::InProgress;
            drop(state);
            self.wake();
        }
    }

    /// Log one frame. A frame that would take the log past [`LOG_LIMIT`]
    /// fails the run with `log_full` and cancels its upstream instead.
    pub(crate) fn append(&self, frame: String) -> Result<(), Stopped> {
        self.log(frame, None, false)
    }

    /// Log the frame that starts answer text or a tool call, and forget the
    /// thinking line, under one lock: a reader is never handed the line
    /// after reading that frame.
    pub(crate) fn append_ending_thinking(&self, frame: String) -> Result<(), Stopped> {
        self.log(frame, None, true)
    }

    /// Log the frame that says `tool_call_id`'s call has finished, and
    /// forget the preview when it belongs to that call, under one lock: a
    /// reader is never handed the call's frame after reading its
    /// completion. A frame of another call stays, so one tool finishing
    /// never blanks a render still running beside it. Ending the run
    /// (`finish`, `cancel`, `drop_now`, a full log) forgets any preview.
    pub(crate) fn append_completing(
        &self,
        frame: String,
        tool_call_id: &str,
    ) -> Result<(), Stopped> {
        self.log(frame, Some(tool_call_id), false)
    }

    fn log(
        &self,
        frame: String,
        completes: Option<&str>,
        ends_thinking: bool,
    ) -> Result<(), Stopped> {
        let mut state = self.lock();
        if state.info.status.is_terminal() {
            return Err(Stopped);
        }
        if state.bytes + frame.len() > LOG_LIMIT {
            let error = RunError {
                code: "log_full".to_owned(),
                message: "The reply passed the 8 MB a run may hold.".to_owned(),
            };
            Self::end(&mut state, RunStatus::Failed, Some(error), (self.clock)());
            drop(state);
            self.cancel.cancel();
            self.wake();
            return Err(Stopped);
        }
        state.bytes += frame.len();
        state.frames.push(Arc::from(frame));
        state.info.last_seq = u32::try_from(state.frames.len()).unwrap_or(u32::MAX);
        if let Some(finished) = completes
            && state
                .preview
                .as_ref()
                .is_some_and(|preview| &*preview.tool_call_id == finished)
        {
            state.preview = None;
        }
        if ends_thinking {
            state.thinking = None;
            state.stretch.live = false;
            state.stretch.press = Press::Open;
        }
        drop(state);
        self.wake();
        Ok(())
    }

    /// Say the run logs the agent loop's events, whatever its kind: a chat
    /// run started with builtins.
    pub(super) fn agent_frames(&self) {
        self.lock().info.frames = RunFrames::Agent;
    }

    /// Keep `data` as the run's latest preview, for `tool_call_id`, and wake
    /// the readers. Not logged; ignored once the run has ended.
    pub(crate) fn preview(&self, tool_call_id: &str, data: String) {
        let mut state = self.lock();
        if state.info.status.is_terminal() {
            return;
        }
        state.previews += 1;
        state.preview = Some(Preview {
            version: state.previews,
            tool_call_id: Arc::from(tool_call_id),
            data: Arc::from(data),
        });
        drop(state);
        self.wake();
    }

    /// Keep `data` as the run's thinking line and wake the readers. Not
    /// logged; ignored once the run has ended.
    pub(crate) fn thinking(&self, data: String) {
        let mut state = self.lock();
        if state.info.status.is_terminal() {
            return;
        }
        state.thinkings += 1;
        state.thinking = Some(Thinking {
            version: state.thinkings,
            data: Arc::from(data),
        });
        drop(state);
        self.wake();
    }

    /// Thinking text has arrived, in a frame already logged: a stretch is
    /// live until the frame that starts answer text or a tool call. Ignored
    /// once the run has ended.
    pub(crate) fn thought(&self) {
        let mut state = self.lock();
        if !state.info.status.is_terminal() && !state.stretch.live {
            state.stretch.live = true;
            state.stretch.number += 1;
            state.stretch.press = Press::Open;
        }
    }

    /// A person asks for the thinking to be wrapped up. Taken only of a run
    /// that can be wrapped up, while a stretch is live, its reply's id is
    /// known, and no press of it is under way or taken: the run's work is then woken to send one. Returns
    /// whether it was taken; otherwise nothing happens.
    pub(super) fn ask_wrap_up(&self) -> bool {
        let mut state = self.lock();
        if state.info.status.is_terminal() || !state.info.can_wrap_up {
            return false;
        }
        let stretch = &mut state.stretch;
        if !stretch.live || stretch.reply.is_none() || stretch.press != Press::Open {
            return false;
        }
        stretch.press = Press::Asked;
        drop(state);
        self.wrap_up.notify_one();
        true
    }

    /// The next press the run is to send, once one is asked for.
    pub(super) async fn asked(&self) -> Asked {
        loop {
            if let Some(asked) = self.take_asked() {
                return asked;
            }
            self.wrap_up.notified().await;
        }
    }

    /// The press asked for in the live stretch, now sent; `None` when none
    /// is, or its stretch ended before it was taken up.
    fn take_asked(&self) -> Option<Asked> {
        let mut state = self.lock();
        let stretch = &mut state.stretch;
        let reply = stretch
            .reply
            .clone()
            .filter(|_| stretch.press == Press::Asked && stretch.live);
        let asked = reply.map(|reply| Asked {
            reply,
            stretch: stretch.number,
        });
        if asked.is_some() {
            stretch.press = Press::Sent;
        }
        drop(state);
        asked
    }

    /// The press sent in stretch `number` was answered: `taken` marks the
    /// stretch pressed; one not taken leaves it open to another press.
    pub(super) fn pressed(&self, number: u64, taken: bool) {
        let mut state = self.lock();
        let stretch = &mut state.stretch;
        if stretch.number == number && stretch.press == Press::Sent {
            stretch.press = if taken { Press::Taken } else { Press::Open };
        }
        drop(state);
    }

    /// Keep `id` as the completion id of the newest frame read. A new id is
    /// a new reply, whose thinking a press has not yet reached: thinking that
    /// goes on in it is a stretch of its own.
    pub(crate) fn completion(&self, id: &str) {
        let mut state = self.lock();
        let stretch = &mut state.stretch;
        if stretch.reply.as_deref() != Some(id) {
            stretch.reply = Some(Arc::from(id));
            if stretch.live {
                stretch.number += 1;
                stretch.press = Press::Open;
            }
        }
        drop(state);
    }

    fn end(state: &mut State, status: RunStatus, error: Option<RunError>, now: u64) {
        state.preview = None;
        state.thinking = None;
        state.stretch.live = false;
        state.stretch.press = Press::Open;
        state.info.status = status;
        state.info.error = error;
        state.info.finished_at_ms = Some(now);
        if !state.awaits_end {
            state.settled = true;
        }
    }

    /// End the run, unless it has ended already. Returns whether this call
    /// ended it.
    pub(super) fn finish(&self, status: RunStatus, error: Option<RunError>) -> bool {
        let mut state = self.lock();
        if state.info.status.is_terminal() {
            return false;
        }
        Self::end(&mut state, status, error, (self.clock)());
        drop(state);
        self.wake();
        true
    }

    /// Cancel: end as `cancelled` if still going, and stop the upstream.
    pub(super) fn cancel(&self) -> RunInfo {
        self.finish(RunStatus::Cancelled, None);
        self.cancel.cancel();
        self.info()
    }

    /// Cancel and mark gone, so every reader ends.
    pub(super) fn drop_now(&self) {
        self.finish(RunStatus::Cancelled, None);
        self.cancel.cancel();
        self.lock().dropped = true;
        self.wake();
    }

    /// A reader of the run's own scope reached its end.
    pub(super) fn mark_read(&self) {
        let now = (self.clock)();
        self.lock().read_to_end_at_ms.get_or_insert(now);
    }

    /// Whether retention has run out for this run at `now`.
    pub(super) fn expired(&self, now: u64) -> bool {
        let (finished, read) = {
            let state = self.lock();
            (state.info.finished_at_ms, state.read_to_end_at_ms)
        };
        let Some(ended) = finished.filter(|_| self.is_ended()) else {
            return false;
        };
        let read_out = read.is_some_and(|read| now >= read.saturating_add(KEEP_AFTER_READ_MS));
        read_out || now >= ended.saturating_add(KEEP_AFTER_END_MS)
    }

    /// What a reader that has seen `cursor` frames should do next.
    pub(super) fn step(&self, cursor: usize) -> Step {
        let state = self.lock();
        if state.dropped {
            return Step::Dropped;
        }
        if cursor < state.frames.len() {
            return Step::Frames(state.frames[cursor..].to_vec());
        }
        if state.settled && state.info.status.is_terminal() {
            return Step::End(state.info.clone());
        }
        Step::Wait {
            preview: state.preview.clone(),
            thinking: state.thinking.clone(),
        }
    }
}
