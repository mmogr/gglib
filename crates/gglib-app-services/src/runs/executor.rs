//! What does a run's work: the seam between the registry and the upstream.
//!
//! The registry owns a run's life; an executor only produces its events. It
//! is handed the request body and a [`RunLog`], and its future is dropped
//! when the run is cancelled or its log fills, which is what drops the
//! upstream connection.
//!
//! An executor hands the log the model's thinking as it comes
//! ([`RunLog::reasoning`]), and the log keeps the run's thinking line from
//! it ([`ThinkingLine`]); the frame that starts answer text or a tool call
//! ends that stretch ([`RunLog::append_ending_thinking`]).
//!
//! While it works, an executor serves the presses a person asks for
//! ([`RunLog::pressing`]): a signal on the run's cell, never its
//! cancellation, wakes it to send one through the door its turns go
//! through, and a press that is taken is logged as the run's mark.

use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use gglib_core::domain::agent::{AgentEvent, PreviewFrame, ThinkingLine};
use gglib_core::domain::runs::RunError;
use gglib_core::ports::thinking_data;
use serde::Serialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::cell::{RunCell, Stopped};
use super::press::{Pressed, Presser};

/// Where an executor writes a run's events.
pub struct RunLog {
    cell: Arc<RunCell>,
    /// The line of the stretch of thinking under way.
    thinking: Mutex<ThinkingLine>,
}

impl RunLog {
    pub(super) fn new(cell: Arc<RunCell>) -> Self {
        Self {
            cell,
            thinking: Mutex::new(ThinkingLine::default()),
        }
    }

    /// The signal that the run is asked to stop: a cancel, or the daemon
    /// shutting down. The run's work is dropped on it; what is done for a
    /// run once its work has ended, the saving of its reply apart, ends on
    /// it too.
    #[must_use]
    pub fn stop(&self) -> CancellationToken {
        self.cell.cancel.clone()
    }

    /// The run's id; the scripted executor finds its script by it.
    #[cfg(test)]
    pub(crate) fn id(&self) -> &str {
        &self.cell.id
    }

    /// The upstream answered with a reply: the run is `in_progress`.
    pub fn started(&self) {
        self.cell.started();
    }

    /// Log one event. An `Err` means the run has ended and the executor
    /// should stop.
    ///
    /// # Errors
    ///
    /// [`Stopped`] once the run has ended.
    pub fn append(&self, frame: String) -> Result<(), Stopped> {
        self.cell.append(frame)
    }

    /// Keep `frame` as the run's latest preview, for `tool_call_id`. It is
    /// sent to readers that have caught up with the log and is never logged:
    /// the log's bytes and `last_seq` do not change.
    pub fn preview(&self, tool_call_id: &str, frame: &PreviewFrame) {
        #[derive(Serialize)]
        struct Data<'a> {
            tool_call_id: &'a str,
            frame: &'a PreviewFrame,
        }
        let data = Data {
            tool_call_id,
            frame,
        };
        if let Ok(json) = serde_json::to_string(&data) {
            self.cell.preview(tool_call_id, json);
        }
    }

    /// Take a piece of the model's thinking, once the frame that carries it
    /// is logged: when it gives a new thinking line, the line is kept as the
    /// run's, beside the log as a preview is, and sent to the readers that
    /// have caught up. The log's bytes and `last_seq` do not change.
    pub fn reasoning(&self, piece: &str) {
        let now = tokio::time::Instant::now().into_std();
        let line = self
            .thinking
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(piece, now);
        if let Some(line) = line {
            self.cell.thinking(thinking_data(&line));
        }
        self.cell.thought();
    }

    /// Keep `id` as the completion id of the newest frame read: the reply a
    /// press that ends the thinking names. Never logged.
    pub fn completion(&self, id: &str) {
        self.cell.completion(id);
    }

    /// Log the event that starts answer text or a tool call, which ends the
    /// stretch of thinking: the run's thinking line is forgotten in the same
    /// step, so no reader gets it after this event, and the next piece of
    /// thinking starts a new stretch.
    ///
    /// # Errors
    ///
    /// [`Stopped`] once the run has ended.
    pub fn append_ending_thinking(&self, frame: String) -> Result<(), Stopped> {
        self.thinking
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .restart();
        self.cell.append_ending_thinking(frame)
    }

    /// Run `work` while serving the presses a person asks for: each one, sent
    /// through `presser` naming the reply being read, and, when it is taken,
    /// the run's mark ([`AgentEvent::ThinkingWrappedUp`]) logged, then
    /// `logged` called with the reply's completion id. A press not taken is
    /// a debug line, and the run goes on. Ends when `work` does, a press in
    /// flight with it.
    pub async fn pressing<T: Send>(
        &self,
        presser: &Presser,
        logged: impl Fn(&str) + Sync,
        work: impl Future<Output = T> + Send,
    ) -> T {
        let serve = async {
            loop {
                let wanted = self.cell.asked().await;
                let answer = presser.press(&wanted.reply).await;
                self.cell.pressed(wanted.stretch, answer == Pressed::Taken);
                if let Pressed::NotTaken(why) = answer {
                    tracing::debug!(run = %self.cell.id, why, "a press to wrap up thinking was not taken");
                } else if self.cell.append(mark()).is_ok() {
                    logged(&wanted.reply);
                }
            }
        };
        tokio::select! {
            out = work => out,
            never = serve => never,
        }
    }

    /// Log the event that says `tool_call_id`'s call has finished, and
    /// forget the run's preview if it belongs to that call, in one step: no
    /// reader gets that call's frame after its completion. Another call's
    /// frame stays.
    ///
    /// # Errors
    ///
    /// [`Stopped`] once the run has ended.
    pub fn append_completing(&self, frame: String, tool_call_id: &str) -> Result<(), Stopped> {
        self.cell.append_completing(frame, tool_call_id)
    }
}

/// The mark a taken press logs, the same text in either kind of run's log:
/// `{"type":"thinking_wrapped_up"}`.
fn mark() -> String {
    serde_json::to_string(&AgentEvent::ThinkingWrappedUp)
        .unwrap_or_else(|_| r#"{"type":"thinking_wrapped_up"}"#.to_owned())
}

/// Produces one kind of run.
#[async_trait]
pub(crate) trait RunExecutor: Send + Sync {
    /// Do the run's work, logging each event. `Ok` completes the run and
    /// `Err` fails it with that error.
    async fn execute(&self, body: Value, log: RunLog) -> Result<(), RunError>;
}
