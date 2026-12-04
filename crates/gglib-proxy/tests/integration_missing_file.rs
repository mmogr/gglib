//! A model whose file is missing, refused at admission, over real HTTP: the
//! status, type and code `docs/error-codes.json` publishes for
//! `model_file_not_found`, and the model's name. The file's path is the
//! serving machine's, and the endpoint's clients can be another machine, so
//! no part of it is in the answer.

mod fixtures;

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use gglib_core::ports::{
    Admission, LaunchOverrides, ModelRuntimeError, ModelRuntimePort, RunningTarget,
};
use reqwest::Client;
use serde_json::{Value, json};

use fixtures::common::spawn_proxy_with_runtime;

const MODEL: &str = "qwen";
/// The missing file, as the launch names it on the machine that serves.
const FILE: &str = "/Users/someone/models/qwen.Q8_0.gguf";

/// A runtime whose model's file is gone.
#[derive(Debug)]
struct FileGone;

#[async_trait]
impl ModelRuntimePort for FileGone {
    async fn admit(
        &self,
        _model_name: &str,
        _num_ctx: Option<u64>,
        _default_ctx: Option<u64>,
        _overrides: LaunchOverrides,
    ) -> Result<Admission, ModelRuntimeError> {
        // The launch names the model as the library does, whatever the
        // request called it.
        Err(ModelRuntimeError::ModelFileNotFound {
            model: MODEL.to_owned(),
            path: FILE.to_owned(),
        })
    }

    async fn current_model(&self) -> Option<RunningTarget> {
        None
    }

    async fn stop_current(&self) -> Result<(), ModelRuntimeError> {
        Ok(())
    }

    async fn stop_model(&self, _model_id: u32) -> Result<bool, ModelRuntimeError> {
        Ok(false)
    }
}

/// The row `docs/error-codes.json` publishes for `code`.
fn published(code: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/error-codes.json");
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the published file"))
            .expect("the published file is JSON");
    file["codes"]
        .as_array()
        .expect("a list of codes")
        .iter()
        .find(|row| row["code"] == code)
        .unwrap_or_else(|| panic!("{code} is published"))
        .clone()
}

#[tokio::test]
async fn a_missing_file_is_refused_by_its_models_name_at_the_chat_and_load_routes() {
    let row = published("model_file_not_found");
    let (base, cancel) = spawn_proxy_with_runtime(
        Arc::new(FileGone) as Arc<dyn ModelRuntimePort>,
        MODEL,
        vec![],
    )
    .await;
    let client = Client::new();
    let chat = |stream: bool| {
        client
            .post(format!("{base}/v1/chat/completions"))
            .json(&json!({
                "model": MODEL,
                "messages": [{ "role": "user", "content": "hello" }],
                "stream": stream
            }))
            .send()
    };
    let load = client
        .post(format!("{base}/v1/gglib/models/{MODEL}/load"))
        .json(&json!({}))
        .send();

    let answers = [
        ("chat", chat(false).await),
        ("chat, streamed", chat(true).await),
        ("load", load.await),
    ];
    for (door, response) in answers {
        let response = response.expect("proxy request");
        assert_eq!(
            Some(u64::from(response.status().as_u16())),
            row["status"].as_u64(),
            "{door}"
        );
        let text = response.text().await.expect("a body");
        let body: Value = serde_json::from_str(&text).expect("a JSON error body");
        let error = &body["error"];
        assert_eq!(error["code"], "model_file_not_found", "{door}: {text}");
        assert_eq!(error["type"], row["type"], "{door}: {text}");
        assert_eq!(
            error["message"], "a file of qwen is missing on the hub",
            "{door}"
        );
        for kept in ["/Users", "someone", "Q8_0.gguf"] {
            assert!(!text.contains(kept), "{door}: {text:?} holds {kept:?}");
        }
    }

    cancel.cancel();
}
