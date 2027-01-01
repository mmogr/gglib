//! What an agent run writes to its conversation.
//!
//! The user's message is saved once the run is accepted. When the request
//! names a row to replace (an edit, or a regenerate), that row and every
//! later row are deleted in the same transaction, so a refused run, or one
//! that never got as far, changes nothing. A conversation's machine is fixed
//! once it has a saved message: a run on another machine than the one it ran
//! on is refused before its message is saved. Once the message is saved, the
//! run names its model on the conversation by its machine, so the chat's next
//! turn, from either door, runs on it, or is refused for being the paired
//! machine's. A turn that said a Thinking choice has the conversation
//! remember it then too. The reply is saved when the run ends, all rows or
//! none, with how long each turn thought: from its first reasoning event to
//! its last, as they were logged. A chat with no title is named after it, when
//! the run completed.
//!
//! The message, the reply and the Thinking choice are written by
//! `gglib_app_services::transcript`, which the CLI's chat saves through too.
//! What is here is this door's own: its refusals, by code, and the model it
//! names on the conversation.

use std::sync::{Arc, OnceLock};

use axum::http::StatusCode;
use gglib_core::domain::agent::AgentMessage;
use gglib_core::domain::runs::{RunError, RunStatus};
use gglib_core::domain::{Machine, ModelRef};
use gglib_core::ports::ChatHistoryError;
use gglib_core::services::AppCore;

use gglib_app_services::transcript::{self, FrameTimes};
use gglib_app_services::{Namer, RunEnded, name_chat};
use tokio_util::sync::CancellationToken;

use crate::error::HttpError;

fn coded(status: StatusCode, code: &'static str, message: impl Into<String>) -> HttpError {
    HttpError::Coded {
        status,
        code,
        message: message.into(),
    }
}

/// Refuse a run on `ran_on` in `conversation_id`, or a model of `ran_on`
/// set on it (`PUT /api/conversations/{id}`), when the conversation ran
/// on another machine, as [`Conversation::machine`] reads it: the one its
/// stored model names, or this one when it stores only a `model_id`. One
/// that names no model takes the run's, and so does one with no saved
/// message: it has not run anywhere yet, and the model it names was only
/// chosen. Paired machines are told apart by
/// fingerprint, so a chat of a machine this one has since replaced is
/// refused as well, rather than sent to whatever has its id on the new one.
///
/// [`Conversation::machine`]: gglib_core::domain::chat::Conversation::machine
///
/// # Errors
///
/// `conflict` (409) for a run on another machine; `internal_error` when the
/// conversation cannot be read.
pub(crate) async fn keep_machine(
    core: &AppCore,
    conversation_id: i64,
    ran_on: &Machine,
) -> Result<(), HttpError> {
    let conversation = core
        .chat_history()
        .get_conversation(conversation_id)
        .await
        .map_err(|_| {
            coded(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "the conversation could not be read",
            )
        })?;
    let Some(conversation) = conversation else {
        return Ok(());
    };
    if conversation
        .machine()
        .is_some_and(|stored| stored != *ran_on)
    {
        let count = core.chat_history().get_message_count(conversation_id).await;
        let count = count.map_err(|_| {
            coded(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "the conversation could not be read",
            )
        })?;
        if count == 0 {
            return Ok(());
        }
    }
    let refusal = match (conversation.machine(), ran_on) {
        (None, _) => return Ok(()),
        (Some(stored), ran_on) if stored == *ran_on => return Ok(()),
        (Some(Machine::Local), _) => {
            "this chat ran on this machine and continues here, on one of its models"
        }
        (Some(Machine::Paired { .. }), Machine::Local) => {
            "this chat ran on the paired machine and continues there, on its model"
        }
        (Some(Machine::Paired { .. }), Machine::Paired { .. }) => {
            "this chat ran on a machine this one is no longer paired with, so it cannot be \
             continued here"
        }
    };
    Err(coded(StatusCode::CONFLICT, "conflict", refusal))
}

/// Refuse to clear the model of a chat that has run: clearing would forget
/// the machine it ran on, and [`keep_machine`] would then let it continue on
/// another. A chat with no saved message, or none stored, clears freely.
///
/// # Errors
///
/// `conflict` for a chat that has run, and `internal_error` for a read that
/// failed.
pub(crate) async fn keep_a_model(core: &AppCore, conversation_id: i64) -> Result<(), HttpError> {
    let unread = || {
        coded(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "the conversation could not be read",
        )
    };
    let history = core.chat_history();
    let conversation = history
        .get_conversation(conversation_id)
        .await
        .map_err(|_| unread())?;
    if conversation.is_none_or(|c| c.machine().is_none()) {
        return Ok(());
    }
    if history
        .get_message_count(conversation_id)
        .await
        .map_err(|_| unread())?
        == 0
    {
        return Ok(());
    }
    Err(coded(
        StatusCode::CONFLICT,
        "conflict",
        "this chat has run, so it keeps a model on the machine it ran on: choose another \
         model there rather than none",
    ))
}

/// Save the request's last message, when it is the user's, to
/// `conversation_id`, as [`transcript::save_user`] writes it. A paired
/// `device`'s message says which.
///
/// # Errors
///
/// The attachment store's refusal of an image the message names, and
/// `internal_error` for a write that failed.
pub(super) async fn save_user(
    core: &AppCore,
    conversation_id: i64,
    last: Option<&AgentMessage>,
    device: Option<&str>,
) -> Result<(), HttpError> {
    let history = core.chat_history();
    let saved = transcript::save_user(history, conversation_id, last, device).await;
    saved.map_err(|e| match e {
        ChatHistoryError::Attachment(refusal) => refusal.into(),
        _ => coded(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "the user's message could not be saved",
        ),
    })
}

/// Name the model a run uses on `conversation_id`, by its machine, as the
/// settings' model: a far run's id on the paired machine, so the chat stays
/// that machine's; a local run's registry id when it is there (none when it
/// is not, which is also the conversation's `model_id`). Its name goes in
/// the settings either way. [`keep_machine`] has refused a run on another
/// machine by then, so this changes the model within the chat's machine.
/// Not saved is logged, not refused: the message is.
pub(super) async fn record_model(
    core: &AppCore,
    conversation_id: i64,
    ran_on: (Option<(u16, i64)>, Option<&ModelRef>),
    name: &str,
) {
    let model = match ran_on {
        (_, Some(far)) => Some(far.clone()),
        (Some((_, model_id)), None) => {
            let registered = core.models().get_by_id(model_id).await.ok().flatten();
            registered.map(|m| ModelRef {
                machine: Machine::Local,
                id: m.id,
            })
        }
        (None, None) => return,
    };
    let recorded = core
        .chat_history()
        .record_model(conversation_id, model, name)
        .await;
    if recorded.is_err() {
        tracing::warn!(
            conversation = conversation_id,
            "an agent run's model was not recorded on its conversation"
        );
    }
}

/// Who names a run's chat, and the signal that calls the naming off: the
/// run's own stop ([`RunLog::stop`](gglib_app_services::RunLog::stop)), which
/// a cancel and the daemon's shutdown both raise.
pub(super) struct Naming {
    pub namer: Namer,
    pub stop: CancellationToken,
}

/// Save the reply to `conversation_id` once the run ends, whatever the end,
/// as [`transcript::save_reply`] writes it from the run's logged frames:
/// every row or none. A reply that could not be saved fails the run. The
/// chat of a run that completed is then named ([`name_chat`]), as `begun`
/// says; a chat that could not be named, or whose naming a stop called off,
/// changes nothing of the run.
///
/// `begun` is set once the turn's writes have begun: while it is empty there
/// is no reply to save.
pub(super) fn save_reply(
    core: Arc<AppCore>,
    conversation_id: i64,
    times: FrameTimes,
    begun: Arc<OnceLock<Naming>>,
) -> RunEnded {
    Box::new(move |info, frames| {
        Box::pin(async move {
            let Some(naming) = begun.get() else {
                return Ok(());
            };
            let finished = info.status == RunStatus::Completed;
            let history = core.chat_history();
            // One time per frame by construction: the loop records it right
            // after the frame is logged, with no await between the two.
            let logged = frames.iter().map(|frame| &**frame);
            let saved =
                transcript::save_reply(history, conversation_id, logged, &times, finished).await;
            let Ok(total) = saved else {
                tracing::warn!(run = %info.id, conversation = conversation_id,
                    "an agent run's reply was not saved");
                return Err(RunError {
                    code: "transcript_not_saved".to_owned(),
                    message: "The reply could not be saved to its conversation.".to_owned(),
                });
            };
            tracing::debug!(run = %info.id, conversation = conversation_id, rows = total,
                "an agent run's reply was saved");
            if finished {
                // A stop now ends the naming and nothing else: the run has
                // ended, and its reply is saved.
                tokio::select! {
                    () = name_chat(history, &naming.namer, conversation_id) => {}
                    () = naming.stop.cancelled() => {
                        tracing::debug!(run = %info.id, conversation = conversation_id,
                            "a chat's naming was called off");
                    }
                }
            }
            Ok(())
        })
    })
}
