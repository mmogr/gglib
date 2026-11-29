//! A press that ends a run's thinking, sent where the run's turns go.
//!
//! A run never talks to llama-server: its turns go through a gglib endpoint,
//! this machine's or, for an agent run on a paired machine's model, that
//! machine's through the tunnel. So the press goes through the same door,
//! with the same key, to the endpoint's `POST /v1/chat/completions/control`
//! (`gglib_proxy::control`), naming the reply's completion id and the model
//! the turns name. The endpoint hands it to the llama-server writing that
//! reply.
//!
//! A press is taken when the endpoint answers 200 `{"success": true}`. Any
//! other answer, or none, is not taken, and the run goes on as it was. What
//! is logged of one is its run's id and why in fixed words, never a frame or
//! a body.

use std::time::Duration;

use gglib_proxy::control::{CONTROL_PATH, Press};
use gglib_runtime::Door;
use serde_json::Value;

/// How long the endpoint may take to answer a press: its own wait for
/// llama-server, and a little over.
const ANSWER_LIMIT: Duration = Duration::from_secs(35);

/// Where a run's presses go, and the model they name.
pub struct Presser {
    client: reqwest::Client,
    door: Door,
    model: String,
}

impl std::fmt::Debug for Presser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Presser")
            .field("door", &self.door)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

/// How a press was answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pressed {
    /// 200 `{"success": true}`: the reply's thinking is ended.
    Taken,
    /// Anything else, with why in fixed words.
    NotTaken(&'static str),
}

impl Presser {
    /// Presses through `door`, naming `model` as the run's turns name it.
    #[must_use]
    pub fn new(door: Door, model: String) -> Self {
        Self {
            client: gglib_proxy::loopback::client(),
            door,
            model,
        }
    }

    /// Send one press for reply `id`.
    pub(super) async fn press(&self, id: &str) -> Pressed {
        let url = format!("{}{CONTROL_PATH}", self.door.root_url);
        let mut request = self
            .client
            .post(url)
            .json(&Press::reasoning_end(id, &self.model))
            .timeout(ANSWER_LIMIT);
        if let Some(key) = &self.door.key {
            request = request.bearer_auth(key);
        }
        let Ok(answer) = request.send().await else {
            return Pressed::NotTaken("the endpoint could not be reached");
        };
        if !answer.status().is_success() {
            return Pressed::NotTaken("the endpoint refused the press");
        }
        let said: Option<Value> = answer.json().await.ok();
        if said.as_ref().and_then(|v| v.get("success")) == Some(&Value::Bool(true)) {
            Pressed::Taken
        } else {
            Pressed::NotTaken("the model's server did not take the press")
        }
    }
}
