//! `POST /v1/gglib/titles` on the real proxy, in front of a stand-in
//! llama-server: what the model is asked, whatever the endpoint's own
//! sampling flags and settings are, and what each reply is answered with.
//! Recorded as `contracts/proxy/titles.json`.

use std::sync::{Arc, Mutex};

use axum::http::HeaderMap;
use axum::routing::post;
use axum::{Json, Router};
use gglib_core::domain::InferenceConfig;
use gglib_proxy::ServeConfig;
use gglib_proxy::titles::TITLES_PATH;
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;

mod fixtures;
use fixtures::common::TaggedCatalog;
use fixtures::scripted::{MODEL, ScriptedRuntime, target};
use fixtures::spawn::{defaults, spawn};

/// A llama-server that answers every chat completion with the text it holds
/// and the reason it stopped there, and keeps the headers and the body of
/// each.
#[derive(Clone, Default)]
struct Llama {
    says: Arc<Mutex<(&'static str, &'static str)>>,
    seen: Arc<Mutex<Vec<(HeaderMap, Value)>>>,
}

impl Llama {
    /// Serve it until the test ends; the port it is on.
    async fn serve(&self) -> u16 {
        let llama = self.clone();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    llama.seen.lock().unwrap().push((headers, body));
                    let (text, stopped) = *llama.says.lock().unwrap();
                    Json(json!({
                        "id": "chatcmpl-title",
                        "object": "chat.completion",
                        "created": 0,
                        "model": MODEL,
                        "choices": [{
                            "index": 0,
                            "message": { "role": "assistant", "content": text },
                            "finish_reason": stopped,
                        }],
                    }))
                },
            ),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await.ok() });
        port
    }
}

/// `body` asked of the route at `base`, from a chat that names its session:
/// the request, the status and the answer.
async fn ask(base: &str, body: Value) -> Value {
    let answer = reqwest::Client::new()
        .post(format!("{base}{TITLES_PATH}"))
        .header("x-gglib-session-id", "the-chat")
        .json(&body)
        .send()
        .await
        .expect("the proxy answers");
    let status = answer.status().as_u16();
    let said: Value = answer.json().await.expect("JSON");
    json!({ "request": body, "status": status, "body": said })
}

/// The route's request, what llama-server is sent, each answer and each
/// refusal, as another client can copy them: `contracts/proxy/titles.json`,
/// rewritten by `GGLIB_RECORD_CONTRACTS=1`.
#[tokio::test]
async fn the_routes_request_answers_and_refusals_are_the_recorded_contract() {
    let llama = Llama::default();
    let runtime = ScriptedRuntime::new(vec![target(llama.serve().await, false)]);
    let proxy = spawn(ServeConfig {
        runtime_port: runtime.clone(),
        catalog_port: Arc::new(TaggedCatalog {
            name: MODEL.into(),
            tags: vec![],
        }),
        // The operator's flags for every client: a title is sampled its own way.
        inference_override: Some(InferenceConfig {
            temperature: Some(0.9),
            max_tokens: Some(4096),
            reasoning_budget_tokens: Some(1024),
            ..InferenceConfig::default()
        }),
        ..defaults().await
    })
    .await;
    let request = json!({
        "model": MODEL,
        "questions": ["how do I fix a slow sqlite query\nthat joins two big tables?"],
    });

    let mut answers = Map::new();
    for (name, says, stopped) in [
        ("title", "Title: \"Slow SQLite join\"", "stop"),
        ("not_a_title", "Sure! Here's a title for your chat", "stop"),
        ("no_topic", "-", "stop"),
        ("cut_off", "Slow SQLite join across two big tab", "length"),
    ] {
        *llama.says.lock().unwrap() = (says, stopped);
        let mut answer = ask(&proxy.base, request.clone()).await;
        answer["model_said"] = json!(says);
        answer["model_stopped"] = json!(stopped);
        answers.insert(name.to_owned(), answer);
    }
    let (headers, forwarded) = llama.seen.lock().unwrap()[0].clone();
    assert!(headers.get("x-gglib-session-id").is_none(), "{headers:?}");

    let asked = runtime.admits();
    let greeting = json!({ "model": MODEL, "questions": ["hi"] });
    let too_little = ask(&proxy.base, greeting).await;
    answers.insert("too_little_to_name".to_owned(), too_little);

    let mut refusals = Map::new();
    let mut unknown_key = request.clone();
    unknown_key["temperature"] = json!(1);
    let mut no_model = request.clone();
    no_model["model"] = json!("no-such-model");
    for (name, body) in [
        ("invalid_request", unknown_key),
        ("model_not_found", no_model),
    ] {
        refusals.insert(name.to_owned(), ask(&proxy.base, body).await);
    }
    assert_eq!(runtime.admits(), asked, "nothing more reached a model");

    let recorded = json!({
        "path": TITLES_PATH,
        "request": request,
        "forwarded_to_llama_server": forwarded,
        "answers": answers,
        "refusals": refusals,
    });
    let text = serde_json::to_string_pretty(&recorded).unwrap() + "\n";
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/proxy/titles.json");
    if std::env::var_os("GGLIB_RECORD_CONTRACTS").is_some() {
        std::fs::write(&path, &text).expect("write titles.json");
    }
    let have = std::fs::read_to_string(&path).expect("read contracts/proxy/titles.json");
    assert_eq!(
        have, text,
        "contracts/proxy/titles.json is stale; rerun with GGLIB_RECORD_CONTRACTS=1"
    );
}
