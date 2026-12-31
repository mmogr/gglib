//! A chat of this machine's is named by the model its reply ran on.
//!
//! The title is asked for where the run's turns went, as a press is
//! (`runs/press.rs`): this machine's endpoint, or the paired machine's
//! through the tunnel, at its `POST /v1/gglib/titles`
//! (`gglib_proxy::titles`), with the same key and naming the same model. The
//! endpoint builds the request and judges the reply; what is decided here is
//! only when a chat is named ([`name_chat`]).
//!
//! What is logged is a chat's id and why in fixed words, never a question, a
//! title or a body.

use std::time::Duration;

use gglib_core::domain::chat::MessageRole;
use gglib_core::domain::conversation_patch::ConversationSettingsPatch;
use gglib_core::domain::title;
use gglib_core::ports::ChatHistoryError;
use gglib_core::services::ChatHistoryService;
use gglib_proxy::titles::{TITLES_PATH, TitleAnswer, TitleRequest};
use gglib_runtime::Door;

/// How long the endpoint may take over a title: a run's readers wait for it.
const ANSWER_LIMIT: Duration = Duration::from_secs(10);

/// The questions a chat holds from which it is named whatever the endpoint
/// answers: with no title from it, by the start of its first question.
const LAST_TRY: usize = 2;

/// Where a chat's title is asked for, and of which model.
#[derive(Clone)]
pub struct Namer {
    client: reqwest::Client,
    door: Door,
    model: String,
}

impl std::fmt::Debug for Namer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Namer")
            .field("door", &self.door)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl Namer {
    /// Asks through `door`, naming `model` as the run's turns name it.
    #[must_use]
    pub fn new(door: Door, model: String) -> Self {
        Self {
            client: gglib_proxy::loopback::client(),
            door,
            model,
        }
    }

    /// The endpoint's answer for the chat `questions` start: its title, or
    /// `None` when it says there is none, which a refusal says too (an
    /// endpoint from before the route, a model that is gone).
    ///
    /// # Errors
    ///
    /// Why it gave no answer, in fixed words: it was not reached, or did not
    /// answer within [`ANSWER_LIMIT`].
    async fn ask(&self, questions: &[String]) -> Result<Option<String>, &'static str> {
        let mut request = self
            .client
            .post(format!("{}{TITLES_PATH}", self.door.root_url))
            .json(&TitleRequest {
                model: self.model.clone(),
                questions: questions.to_vec(),
            })
            .timeout(ANSWER_LIMIT);
        if let Some(key) = &self.door.key {
            request = request.bearer_auth(key);
        }
        let answer = request
            .send()
            .await
            .map_err(|_| "the endpoint did not answer")?;
        if !answer.status().is_success() {
            tracing::debug!("the endpoint refused a chat's title");
            return Ok(None);
        }
        let answer: TitleAnswer = answer
            .json()
            .await
            .map_err(|_| "the endpoint's answer could not be read")?;
        Ok(answer.title)
    }
}

/// Name conversation `id` if it has no title.
///
/// A chat `namer`'s endpoint says has no title is left untitled while it
/// holds one question, to be asked about again when its next reply ends, and
/// from its second is called by the start of its first ([`title::fallback`]).
/// An endpoint that gives no answer settles nothing: the chat is asked about
/// again when its next reply ends, however many questions it holds. A chat
/// with a title keeps it. A read or write that fails leaves the chat as it is
/// and is logged.
pub async fn name_chat(history: &ChatHistoryService, namer: &Namer, id: i64) {
    match try_name(history, namer, id).await {
        Ok(true) => tracing::debug!(conversation = id, "a chat was named"),
        Ok(false) => {}
        Err(_) => tracing::warn!(conversation = id, "a chat could not be named"),
    }
}

/// [`name_chat`], saying whether a title was written.
async fn try_name(
    history: &ChatHistoryService,
    namer: &Namer,
    id: i64,
) -> Result<bool, ChatHistoryError> {
    if !untitled(history, id).await? {
        return Ok(false);
    }
    let messages = history.get_messages(id).await?;
    let questions: Vec<String> = messages
        .into_iter()
        .filter(|message| message.role == MessageRole::User)
        .map(|message| message.content)
        .collect();
    if questions.is_empty() {
        return Ok(false);
    }
    let title = match namer.ask(&questions).await {
        Ok(Some(title)) => title,
        Ok(None) if questions.len() >= LAST_TRY => title::fallback(&questions),
        Ok(None) => return Ok(false),
        Err(why) => {
            tracing::debug!(
                conversation = id,
                why,
                "a chat's title was not answered for"
            );
            return Ok(false);
        }
    };
    // Read again: a person may have named the chat while the model was asked.
    if !untitled(history, id).await? {
        return Ok(false);
    }
    history
        .update_conversation(
            id,
            Some(title),
            None,
            ConversationSettingsPatch::default(),
            None,
        )
        .await?;
    Ok(true)
}

/// Whether conversation `id` is there and has no title.
async fn untitled(history: &ChatHistoryService, id: i64) -> Result<bool, ChatHistoryError> {
    let conversation = history.get_conversation(id).await?;
    Ok(conversation.is_some_and(|chat| chat.title.is_empty()))
}

#[cfg(test)]
#[path = "naming_tests.rs"]
mod naming_tests;
