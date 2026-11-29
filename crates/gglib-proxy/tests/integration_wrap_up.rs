//! `POST /v1/chat/completions/control` on the real proxy, in front of
//! stand-in llama-servers: the press reaches the server of the model it names
//! as llama-server documents it, and its answer comes back unchanged; where
//! there is nothing to hand it to it is refused in fixed words, nothing is
//! sent and nothing is loaded; and it is answered while its reply still
//! streams. A client's own chat request is given no key it did not send.
//!
//! The route's request, what llama-server is sent, and each refusal are
//! recorded as `contracts/proxy/control.json`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use gglib_core::ports::{
    Admission, LaunchOverrides, ModelRuntimeError, ModelRuntimePort, ProcessHandle, RunningTarget,
};
use gglib_core::{CorsConfig, ProxyAccessConfig};
use serde_json::{Value, json};

mod fixtures;
use fixtures::common::{MultiModelCatalog, settings_listing};
use fixtures::spawn::{Spawned, defaults, spawn};
use fixtures::standin_llama::{REPLY_ID, StandIn, standin};

/// The servers this runtime has running, and the model it says it serves.
#[derive(Debug, Default)]
struct Servers {
    running: Vec<ProcessHandle>,
    serving: Option<(u16, u32, &'static str)>,
    admitted: AtomicU64,
}

impl Servers {
    fn running(servers: &[(i64, &str, u16)]) -> Self {
        Self {
            running: servers
                .iter()
                .map(|&(id, name, port)| ProcessHandle::new(id, name.to_owned(), None, port, 1))
                .collect(),
            ..Self::default()
        }
    }
}

#[async_trait]
impl ModelRuntimePort for Servers {
    async fn admit(
        &self,
        _model_name: &str,
        _num_ctx: Option<u64>,
        _default_ctx: Option<u64>,
        _overrides: LaunchOverrides,
    ) -> Result<Admission, ModelRuntimeError> {
        self.admitted.fetch_add(1, Ordering::SeqCst);
        let first = self.running.first().expect("a server to admit to");
        Ok(Admission::detached(RunningTarget::local(
            first.port,
            u32::try_from(first.model_id).unwrap(),
            first.model_name.clone(),
            4096,
            false,
        )))
    }

    async fn current_model(&self) -> Option<RunningTarget> {
        self.serving
            .map(|(port, id, name)| RunningTarget::local(port, id, name.to_owned(), 4096, false))
    }

    async fn list_running(&self) -> Vec<ProcessHandle> {
        self.running.clone()
    }

    async fn stop_current(&self) -> Result<(), ModelRuntimeError> {
        Ok(())
    }

    async fn stop_model(&self, _model_id: u32) -> Result<bool, ModelRuntimeError> {
        Ok(false)
    }
}

/// Two models, `alpha` (id 1) and `beta` (id 2), and the profile `coding`.
async fn proxy(runtime: Arc<Servers>, access: ProxyAccessConfig) -> Spawned {
    spawn(gglib_proxy::ServeConfig {
        runtime_port: runtime,
        catalog_port: Arc::new(MultiModelCatalog(vec![
            ("alpha".to_owned(), vec![]),
            ("beta".to_owned(), vec![]),
        ])),
        settings_repo: Arc::new(settings_listing("coding")),
        access,
        ..defaults().await
    })
    .await
}

/// Press `body` at `base`, with `key` as the bearer; the status and the body.
async fn press(base: &str, body: &str, key: Option<&str>) -> (u16, Value) {
    let mut request = reqwest::Client::new()
        .post(format!("{base}/v1/chat/completions/control"))
        .header("content-type", "application/json")
        .body(body.to_owned());
    if let Some(key) = key {
        request = request.bearer_auth(key);
    }
    let answer = request.send().await.expect("the proxy answers");
    let status = answer.status().as_u16();
    let text = answer.text().await.unwrap();
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

fn pressing(model: &str) -> String {
    json!({ "id": REPLY_ID, "action": "reasoning_end", "model": model }).to_string()
}

/// What `control_request.md` says llama-server is sent for a reply that
/// streams [`REPLY_ID`]: one POST of JSON, the id and the action alone.
fn assert_handed_the_press(server: &StandIn) {
    let presses = server.presses();
    assert_eq!(presses.len(), 1, "{presses:?}");
    assert_eq!(presses[0].content_type.as_deref(), Some("application/json"));
    assert_eq!(
        presses[0].body,
        json!({ "id": REPLY_ID, "action": "reasoning_end" })
    );
}

/// Each of llama-server's three answers comes back as it came, and the
/// server is handed the press as llama-server documents it.
#[tokio::test]
async fn the_press_reaches_the_models_server_and_its_answer_comes_back_unchanged() {
    let answers = [
        r#"{"success":true}"#,
        r#"{"success":false,"message":"no active completion for this id"}"#,
        r#"{"success":false,"message":"reasoning control not enabled for this completion"}"#,
    ];
    for said in answers {
        let server = standin().await;
        server.answer(200, said);
        let runtime = Arc::new(Servers::running(&[(1, "alpha", server.port)]));
        let proxy = proxy(Arc::clone(&runtime), ProxyAccessConfig::default()).await;

        let (status, body) = press(&proxy.base, &pressing("alpha"), None).await;

        assert_eq!(status, 200);
        assert_eq!(body, serde_json::from_str::<Value>(said).unwrap());
        assert_handed_the_press(&server);
        assert_eq!(runtime.admitted.load(Ordering::SeqCst), 0);
        proxy.cancel.cancel();
    }
}

/// A press llama-server takes is counted once in the model's row of the
/// dashboard's defect counts, where a loop guard trip is; one it does not
/// take is not counted.
#[tokio::test]
async fn a_taken_press_is_counted_once_where_a_loop_guard_trip_is() {
    let server = standin().await;
    let runtime = Arc::new(Servers::running(&[(1, "alpha", server.port)]));
    let proxy = proxy(runtime, ProxyAccessConfig::default()).await;
    let counted = || async {
        let status: Value = reqwest::get(format!("{}/v1/gglib/proxy/status", proxy.base))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        status["per_model_defects"]["alpha"]["thinking_wrapped_up"].as_u64()
    };

    server.answer(
        200,
        r#"{"success":false,"message":"no active completion for this id"}"#,
    );
    press(&proxy.base, &pressing("alpha"), None).await;
    assert_eq!(counted().await.unwrap_or(0), 0);

    server.answer(200, r#"{"success":true}"#);
    press(&proxy.base, &pressing("alpha"), None).await;
    assert_eq!(counted().await, Some(1));
}

/// With two models running, the press reaches the server of the one it
/// names, the one outside the primary slot included; the other hears
/// nothing.
#[tokio::test]
async fn the_press_reaches_the_server_of_the_model_it_names_of_two() {
    let (first, second) = (standin().await, standin().await);
    let mut servers = Servers::running(&[(1, "alpha", first.port), (2, "beta", second.port)]);
    servers.serving = Some((first.port, 1, "alpha"));
    let proxy = proxy(Arc::new(servers), ProxyAccessConfig::default()).await;

    let (status, _) = press(&proxy.base, &pressing("beta"), None).await;

    assert_eq!(status, 200);
    assert_handed_the_press(&second);
    assert!(first.seen().is_empty(), "{:?}", first.seen());
}

/// A model named as a chat request may name it, by its id, its name or its
/// name with a `:profile`, finds the same running server, and loads nothing.
#[tokio::test]
async fn a_model_named_as_a_chat_names_it_finds_the_same_server() {
    for named in ["2", "beta", "beta:coding"] {
        let server = standin().await;
        let runtime = Arc::new(Servers::running(&[(2, "beta", server.port)]));
        let proxy = proxy(Arc::clone(&runtime), ProxyAccessConfig::default()).await;

        let (status, _) = press(&proxy.base, &pressing(named), None).await;

        assert_eq!(status, 200, "{named}");
        assert_handed_the_press(&server);
        assert_eq!(runtime.admitted.load(Ordering::SeqCst), 0, "{named}");
    }
}

/// A model that is not running is refused in fixed words; nothing is sent
/// and nothing is admitted.
#[tokio::test]
async fn a_model_not_running_is_refused_and_nothing_is_loaded() {
    let server = standin().await;
    let runtime = Arc::new(Servers::running(&[(1, "alpha", server.port)]));
    let proxy = proxy(Arc::clone(&runtime), ProxyAccessConfig::default()).await;

    let (status, body) = press(&proxy.base, &pressing("beta"), None).await;

    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "model_not_running");
    assert_eq!(
        body["error"]["message"],
        "Model 'beta' is not running here, so no reply of it is thinking. A press never loads a model."
    );
    assert!(server.seen().is_empty());
    assert_eq!(runtime.admitted.load(Ordering::SeqCst), 0);
}

/// A model the in-process engine serves, with no llama-server of its own,
/// is refused in fixed words, and nothing is sent.
#[tokio::test]
async fn a_model_the_in_process_engine_serves_is_refused() {
    let server = standin().await;
    let runtime = Arc::new(Servers {
        serving: Some((server.port, 2, "beta")),
        ..Servers::default()
    });
    let proxy = proxy(Arc::clone(&runtime), ProxyAccessConfig::default()).await;

    let (status, body) = press(&proxy.base, &pressing("beta"), None).await;

    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "cannot_wrap_up");
    assert_eq!(
        body["error"]["message"],
        "Model 'beta' runs in gglib's own engine, which cannot end a reply's thinking."
    );
    assert!(server.seen().is_empty());
}

/// A body that is not a press is refused as an invalid request in the
/// proxy's own shape, and nothing is sent.
#[tokio::test]
async fn a_body_that_is_not_a_press_is_refused_and_nothing_is_sent() {
    let server = standin().await;
    let runtime = Arc::new(Servers::running(&[(1, "alpha", server.port)]));
    let proxy = proxy(runtime, ProxyAccessConfig::default()).await;
    let bodies = [
        json!({ "action": "reasoning_end", "model": "alpha" }).to_string(),
        json!({ "id": REPLY_ID, "model": "alpha" }).to_string(),
        json!({ "id": REPLY_ID, "action": "reasoning_end" }).to_string(),
        json!({ "id": "", "action": "reasoning_end", "model": "alpha" }).to_string(),
        json!({ "id": REPLY_ID, "action": "answer_now", "model": "alpha" }).to_string(),
        json!({ "id": 7, "action": "reasoning_end", "model": "alpha" }).to_string(),
        json!(["not", "an", "object"]).to_string(),
        "not json".to_owned(),
    ];
    for body in bodies {
        let (status, answer) = press(&proxy.base, &body, None).await;
        assert_eq!(status, 400, "{body}");
        assert_eq!(answer["error"]["code"], "invalid_request", "{body}");
        assert_eq!(answer["error"]["type"], "invalid_request_error", "{body}");
        assert_eq!(
            answer["error"]["message"],
            gglib_proxy_not_a_press(),
            "{body}"
        );
    }
    assert!(server.seen().is_empty());
}

/// The fixed words a body that is not a press is refused with.
fn gglib_proxy_not_a_press() -> &'static str {
    "A press is {\"id\": the reply's completion id, \"action\": \"reasoning_end\", \"model\": \
     the model the reply is from}, each a string that is not empty."
}

/// The route is behind the endpoint's key, as every other route is.
#[tokio::test]
async fn the_route_is_behind_the_endpoints_key() {
    let server = standin().await;
    let runtime = Arc::new(Servers::running(&[(1, "alpha", server.port)]));
    let access = ProxyAccessConfig::new(
        CorsConfig::LocalOnly,
        Some("k".to_owned()),
        "127.0.0.1",
        vec![],
    );
    let proxy = proxy(runtime, access).await;

    let (status, body) = press(&proxy.base, &pressing("alpha"), None).await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], "invalid_api_key");
    assert!(server.seen().is_empty());

    let (status, _) = press(&proxy.base, &pressing("alpha"), Some("k")).await;
    assert_eq!(status, 200);
    assert_handed_the_press(&server);
}

/// A press sent while the model's reply still streams is answered while
/// the stream is open, and takes no place in the admission queue: the chat
/// request was admitted once, and the press not at all. The stand-in's
/// reply ends only once the press has reached it, or after its hold, which
/// is longer than the press's limit here: a press that waited behind the
/// reply would not be answered in time.
#[tokio::test]
async fn a_press_is_answered_while_its_reply_still_streams() {
    let server = standin().await;
    let runtime = Arc::new(Servers::running(&[(1, "alpha", server.port)]));
    let proxy = proxy(Arc::clone(&runtime), ProxyAccessConfig::default()).await;
    let holding = Arc::clone(&server.holding);
    let base = proxy.base.clone();
    let chat = tokio::spawn(async move {
        let answer = reqwest::Client::new()
            .post(format!("{base}/v1/chat/completions"))
            .json(&json!({ "model": "alpha", "stream": true, "messages": [{ "role": "user", "content": "hi" }] }))
            .send()
            .await
            .unwrap();
        answer.text().await.unwrap()
    });
    tokio::time::timeout(Duration::from_secs(10), holding.notified())
        .await
        .expect("the reply is streaming and holding");

    let (status, body) = tokio::time::timeout(
        Duration::from_secs(5),
        press(&proxy.base, &pressing("alpha"), None),
    )
    .await
    .expect("the press is answered while its reply streams");

    assert_eq!((status, body), (200, json!({ "success": true })));
    let reply = chat.await.unwrap();
    assert!(reply.contains("The answer."), "{reply}");
    assert_eq!(runtime.admitted.load(Ordering::SeqCst), 1);
}

/// A server that cannot be reached, or answers with something not JSON, is
/// an upstream error in fixed words.
#[tokio::test]
async fn a_server_that_cannot_answer_is_an_upstream_error() {
    let refusing = gglib_test_http::RefusingPort::hold().unwrap();
    let runtime = Arc::new(Servers::running(&[(1, "alpha", refusing.port())]));
    let proxy_at = proxy(runtime, ProxyAccessConfig::default()).await;
    let (status, body) = press(&proxy_at.base, &pressing("alpha"), None).await;
    assert_eq!(status, 502);
    assert_eq!(body["error"]["code"], "upstream_error");
    assert_eq!(
        body["error"]["message"],
        "The model's server could not be reached to end its thinking."
    );

    let server = standin().await;
    server.answer(200, "<html>not json</html>");
    let runtime = Arc::new(Servers::running(&[(1, "alpha", server.port)]));
    let proxy_at = proxy(runtime, ProxyAccessConfig::default()).await;
    let (status, body) = press(&proxy_at.base, &pressing("alpha"), None).await;
    assert_eq!(status, 502);
    assert_eq!(body["error"]["code"], "upstream_error");
    assert_eq!(
        body["error"]["message"],
        "The model's server answered the press with something not JSON."
    );
}

/// A client's own chat request is not given `reasoning_control`, and one it
/// sent reaches llama-server as it sent it.
#[tokio::test]
async fn a_clients_own_request_is_given_no_reasoning_control() {
    for said in [None, Some(false), Some(true)] {
        let server = standin().await;
        let runtime = Arc::new(Servers::running(&[(1, "alpha", server.port)]));
        let proxy = proxy(runtime, ProxyAccessConfig::default()).await;
        let mut body = json!({ "model": "alpha", "stream": true, "messages": [{ "role": "user", "content": "hi" }] });
        if let Some(said) = said {
            body["reasoning_control"] = json!(said);
        }
        let chat = reqwest::Client::new()
            .post(format!("{}/v1/chat/completions", proxy.base))
            .json(&body);
        let held = pressing("alpha");
        // Pressed so the stand-in's reply does not hold for its full wait.
        let (answer, _) = tokio::join!(async { chat.send().await.unwrap().text().await }, async {
            tokio::time::timeout(Duration::from_secs(10), server.holding.notified())
                .await
                .expect("the reply holds");
            press(&proxy.base, &held, None).await
        });
        answer.unwrap();

        let chats = server.chats();
        assert_eq!(chats.len(), 1);
        assert_eq!(
            chats[0].body.get("reasoning_control"),
            said.map(Value::Bool).as_ref(),
            "{said:?}"
        );
    }
}

/// The route's request, what llama-server is sent, each answer and each
/// refusal, as another client can copy them: `contracts/proxy/control.json`,
/// rewritten by `GGLIB_RECORD_CONTRACTS=1`.
#[tokio::test]
async fn the_routes_request_and_refusals_are_the_recorded_contract() {
    let server = standin().await;
    let mut servers = Servers::running(&[(1, "alpha", server.port)]);
    servers.serving = Some((server.port, 1, "alpha"));
    let proxy_at = proxy(Arc::new(servers), ProxyAccessConfig::default()).await;
    let request = pressing("alpha");
    let mut answers = serde_json::Map::new();
    let llama_answers = [
        ("taken", r#"{"success":true}"#),
        (
            "reply_ended",
            r#"{"success":false,"message":"no active completion for this id"}"#,
        ),
        (
            "not_armed",
            r#"{"success":false,"message":"reasoning control not enabled for this completion"}"#,
        ),
    ];
    for (name, said) in llama_answers {
        server.answer(200, said);
        let (status, body) = press(&proxy_at.base, &request, None).await;
        answers.insert(name.to_owned(), json!({ "status": status, "body": body }));
    }
    let forwarded = server.presses()[0].body.clone();

    let engine_server = standin().await;
    let engine = Arc::new(Servers {
        serving: Some((engine_server.port, 2, "beta")),
        ..Servers::default()
    });
    let engine_proxy = proxy(engine, ProxyAccessConfig::default()).await;
    let refusing = gglib_test_http::RefusingPort::hold().unwrap();
    let gone = proxy(
        Arc::new(Servers::running(&[(1, "alpha", refusing.port())])),
        ProxyAccessConfig::default(),
    )
    .await;
    let mut refusals = serde_json::Map::new();
    let refused = [
        (
            "not_a_press",
            &proxy_at.base,
            json!({ "id": REPLY_ID, "model": "alpha" }).to_string(),
        ),
        ("model_not_running", &proxy_at.base, pressing("beta")),
        ("cannot_wrap_up", &engine_proxy.base, pressing("beta")),
        ("upstream_error", &gone.base, pressing("alpha")),
    ];
    for (name, base, body) in refused {
        let (status, answer) = press(base, &body, None).await;
        refusals.insert(
            name.to_owned(),
            json!({ "request": serde_json::from_str::<Value>(&body).unwrap(), "status": status, "body": answer }),
        );
    }
    let recorded = json!({
        "path": "/v1/chat/completions/control",
        "request": serde_json::from_str::<Value>(&request).unwrap(),
        "forwarded_to_llama_server": forwarded,
        "answers": answers,
        "refusals": refusals,
    });
    let text = serde_json::to_string_pretty(&recorded).unwrap() + "\n";
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/proxy/control.json");
    if std::env::var_os("GGLIB_RECORD_CONTRACTS").is_some() {
        std::fs::write(&path, &text).expect("write control.json");
    }
    let have = std::fs::read_to_string(&path).expect("read contracts/proxy/control.json");
    assert_eq!(
        have, text,
        "contracts/proxy/control.json is stale; rerun with GGLIB_RECORD_CONTRACTS=1"
    );
}
