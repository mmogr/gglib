//! Tests for [`super::await_shutdown`] and [`super::teardown`].
//!
//! Split out via `#[path]`, as this repo's other test modules are.

use gglib_core::ports::{RunEvent, RunScope, RunsPort};

use super::*;

/// The signal path must cancel the token, not merely observe it.
///
/// Without this, everything bounded by the token — `/api/events` above all —
/// never ends, so `with_graceful_shutdown` never returns and `perform_shutdown`
/// never runs. Ctrl-C, `systemctl stop` and `kill` all take this path, so the
/// bug hid behind the one trigger that did work: the API route, which cancels
/// the token itself.
#[tokio::test]
async fn the_signal_path_cancels_the_token() {
    let token = CancellationToken::new();
    await_shutdown(std::future::ready(()), token.clone()).await;
    assert!(token.is_cancelled());
}

/// The API path already cancels the token before this future is polled; firing
/// it again must be harmless, which is what lets the cancel be unconditional.
#[tokio::test]
async fn the_api_path_tolerates_a_second_cancel() {
    let token = CancellationToken::new();
    token.cancel();
    await_shutdown(std::future::pending(), token.clone()).await;
    assert!(token.is_cancelled());
}

/// The watchdog outlasts a render stop, which teardown's stop of every model
/// can wait out, with the rest of the teardown's time on top: a watchdog
/// shorter than the wait would cut the stop off and leave the image model's
/// process to the next start's orphan sweep.
#[test]
fn the_watchdog_outlasts_a_render_stop() {
    assert_eq!(RENDER_STOP_WAIT, Duration::from_secs(20));
    assert_eq!(SHUTDOWN_WATCHDOG, Duration::from_secs(30));
    assert!(SHUTDOWN_WATCHDOG >= RENDER_STOP_WAIT + RUNS_DRAIN + MCP_STOP + TRIP_LOG_DRAIN);
    assert!(
        MCP_STOP > gglib_mcp::SERVER_EXIT_GRACE,
        "the servers' grace fits inside the teardown's bound on stopping them"
    );
}

/// The daemon's teardown writes what the loop guard recorded — through the
/// chain the daemon builds, from the bootstrap's writer to the drain, so a link
/// left out anywhere in it fails here: the bootstrap's writer, the service
/// graph's supervisor, the proxy's step with the session id, and the drain.
/// `perform_shutdown`'s call to `teardown`, and `run_daemon`'s to
/// `perform_shutdown`, are outside it and are held by review: the watchdog and
/// the pidfile audit have no place in a test.
///
/// The request names a catalogued model whose file does not exist, so nothing
/// is sent upstream: the guard scans only a request that resolves to a model,
/// the step records before admission, lets the request go on under the default
/// mode, and admission's refusal for the missing file is what the client gets.
#[tokio::test]
async fn teardown_writes_what_the_loop_guard_recorded() {
    use gglib_core::domain::loop_guard_log::epoch_day;
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("gglib.db");
    let state: AppState = std::sync::Arc::new(
        crate::bootstrap::bootstrap(crate::ServerConfig {
            base_port: Some(19_000),
            llama_server_path: "/nonexistent/llama-server".into(),
            sd_server_path: "/nonexistent/sd-server".into(),
            max_concurrent_agent_loops: 1,
            db_path: Some(db.clone()),
            device_keys_path: Some(dir.path().join("remote_devices")),
        })
        .await
        .expect("bootstrap an isolated context"),
    );
    let looping = gglib_core::domain::NewModel::new(
        "looping".to_owned(),
        "/nonexistent/looping.gguf".into(),
        Some(7.0),
        chrono::Utc::now(),
    );
    state.core.models().add(looping).await.unwrap();
    let addr = state
        .proxy
        .start(
            gglib_runtime::proxy::ProxyConfig {
                host: "127.0.0.1".into(),
                port: 0,
                ..Default::default()
            },
            None,
        )
        .await
        .expect("start the proxy on a free port");

    // Three identical batches of a mutating tool, each answered the same way.
    let call = json!({ "role": "assistant", "content": null, "tool_calls": [{
        "id": "c1", "type": "function",
        "function": { "name": "write_file", "arguments": "{\"path\":\"a\"}" }
    }] });
    let answer = json!({ "role": "tool", "tool_call_id": "c1", "content": "1 file changed" });
    let mut messages = vec![json!({ "role": "user", "content": "go" })];
    for _ in 0..3 {
        messages.push(call.clone());
        messages.push(answer.clone());
    }
    messages.push(json!({ "role": "user", "content": "continue" }));
    gglib_proxy::loopback::client_builder()
        .build()
        .unwrap()
        .post(format!("http://{addr}/v1/chat/completions"))
        .header("x-gglib-session-id", "s1")
        .json(&json!({ "model": "looping", "messages": messages }))
        .send()
        .await
        .expect("the proxy answers");

    teardown(&state).await;

    // Read back through the context's own reader — the one the route answers
    // from — over the database the writer wrote to.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let days = state
        .loop_guard_trips
        .summary(epoch_day(now) - 1)
        .await
        .unwrap();
    assert_eq!(days.len(), 1, "{days:?}");
    assert_eq!(
        (
            days[0].scanned,
            days[0].trips,
            days[0].loops,
            days[0].sessions
        ),
        (1, 1, 1, 1)
    );
}

/// Teardown drops every run; the registry's own tests show that ends its
/// readers and cancels a live one. The run goes through a
/// real proxy, to a model that does not exist, so it fails there rather than
/// for want of a proxy: the daemon's own registry reaches its own proxy.
#[tokio::test]
async fn teardown_drops_every_run() {
    use futures_util::StreamExt as _;
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let state: AppState = std::sync::Arc::new(
        crate::bootstrap::bootstrap(crate::ServerConfig {
            base_port: Some(19_100),
            llama_server_path: "/nonexistent/llama-server".into(),
            sd_server_path: "/nonexistent/sd-server".into(),
            max_concurrent_agent_loops: 1,
            db_path: Some(dir.path().join("gglib.db")),
            device_keys_path: Some(dir.path().join("remote_devices")),
        })
        .await
        .expect("bootstrap an isolated context"),
    );
    state
        .proxy
        .start(
            gglib_runtime::proxy::ProxyConfig {
                host: "127.0.0.1".into(),
                port: 0,
                ..Default::default()
            },
            None,
        )
        .await
        .expect("start the proxy on a free port");
    let body =
        json!({ "model": "no-such-model", "messages": [{ "role": "user", "content": "hi" }] });
    state.runs.create(RunScope::Local, "r-1", body).unwrap();
    let mut events = state.runs.events(&RunScope::Local, "r-1", 0).unwrap();
    let mut end = None;
    while let Some(event) = events.next().await {
        if let RunEvent::End(info) = event {
            end = Some(info);
        }
    }
    let error = end.and_then(|info| info.error).expect("the run failed");
    assert_ne!(error.code, "proxy_not_running", "{error:?}");

    teardown(&state).await;

    assert!(state.runs.list(&RunScope::Local).runs.is_empty());
}

/// The teardown waits for the runs to handle their ends (an agent run
/// saving its reply), and the wait is bounded: a run whose end never
/// finishes being handled holds shutdown for `RUNS_DRAIN`, no longer.
#[tokio::test]
async fn teardown_waits_for_the_runs_ends_but_never_past_its_bound() {
    use gglib_app_services::{Reservation, RunEnded, RunSpec};
    use gglib_core::domain::runs::RunKind;

    let dir = tempfile::tempdir().unwrap();
    let state: AppState = std::sync::Arc::new(
        crate::bootstrap::bootstrap(crate::ServerConfig {
            base_port: Some(19_300),
            llama_server_path: "/nonexistent/llama-server".into(),
            sd_server_path: "/nonexistent/sd-server".into(),
            max_concurrent_agent_loops: 1,
            db_path: Some(dir.path().join("gglib.db")),
            device_keys_path: Some(dir.path().join("remote_devices")),
        })
        .await
        .expect("bootstrap an isolated context"),
    );
    let spec = RunSpec {
        kind: RunKind::Agent,
        model: None,
        conversation_id: None,
        can_wrap_up: false,
    };
    let Ok(Reservation::New(reserved)) = state.runs.reserve(RunScope::Local, "a1", spec) else {
        panic!("a new reservation");
    };
    let never: RunEnded = Box::new(|_, _| Box::pin(std::future::pending()));
    reserved.start(|_| Box::pin(std::future::pending()), never);

    let began = std::time::Instant::now();
    tokio::time::timeout(RUNS_DRAIN + Duration::from_secs(5), teardown(&state))
        .await
        .expect("the teardown does not hang on a run");

    assert!(
        began.elapsed() >= RUNS_DRAIN,
        "it waited: {:?}",
        began.elapsed()
    );
}

/// Teardown stops every MCP server, with what each started (#2012). A
/// server leads a process group of its own on macOS and Linux, so nothing
/// sent to the daemon reaches it: the teardown is what stops it. Each
/// stand-in is started through a shim, as `npx.cmd` is, and ignores its
/// input closing, so each is ended at its grace; the process behind every
/// shim must be gone once the teardown is done. The servers are stopped
/// together, so the teardown takes one grace, not one each.
#[tokio::test]
async fn teardown_stops_every_mcp_server_and_what_it_started() {
    const SERVERS: u32 = 3;
    let dir = tempfile::tempdir().unwrap();
    let state: AppState = std::sync::Arc::new(
        crate::bootstrap::bootstrap(crate::ServerConfig {
            base_port: Some(19_400),
            llama_server_path: "/nonexistent/llama-server".into(),
            sd_server_path: "/nonexistent/sd-server".into(),
            max_concurrent_agent_loops: 1,
            db_path: Some(dir.path().join("gglib.db")),
            device_keys_path: Some(dir.path().join("remote_devices")),
        })
        .await
        .expect("bootstrap an isolated context"),
    );
    let mut behind = Vec::new();
    for n in 0..SERVERS {
        behind.push(started_stand_in(&state, dir.path(), n).await);
    }

    let began = std::time::Instant::now();
    teardown(&state).await;
    let took = began.elapsed();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while behind.iter().any(Behind::running) {
        assert!(
            std::time::Instant::now() < deadline,
            "a server behind a shim was still running 5s after the teardown"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        took < 2 * gglib_mcp::SERVER_EXIT_GRACE,
        "the teardown took {took:?} over {SERVERS} servers: they were not stopped together"
    );
}

/// Add stand-in `n` to the daemon's MCP servers and start it through a shim:
/// it writes its pid, answers `initialize` and `tools/list` before they are
/// asked, and sleeps.
async fn started_stand_in(state: &AppState, dir: &std::path::Path, n: u32) -> Behind {
    use gglib_core::NewMcpServer;

    const INITIALIZED: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","serverInfo":{"name":"stand-in"},"capabilities":{"tools":{}}}}"#;
    const NO_TOOLS: &str = r#"{"jsonrpc":"2.0","id":2,"result":{"tools":[]}}"#;
    let dir = dir.join(format!("server-{n}"));
    std::fs::create_dir(&dir).unwrap();
    let pid_file = dir.join("server.pid");
    let server = gglib_test_proc::install(
        &dir,
        "server",
        &format!(
            "pid {}\nprint {INITIALIZED}\nprint {NO_TOOLS}\nsleep 30",
            pid_file.display()
        ),
    );
    let shim = gglib_test_proc::wrap(&dir, "server-shim", &server);
    let added = state
        .mcp
        .add_server(NewMcpServer::new_stdio(
            format!("stand-in-{n}"),
            shim.to_string_lossy(),
            Vec::new(),
            None,
        ))
        .await
        .expect("add the stand-in");
    state
        .mcp
        .start_server(added.id)
        .await
        .expect("start the stand-in through its shim");
    let behind = Behind(
        std::fs::read_to_string(&pid_file)
            .expect("the stand-in wrote its pid before it answered")
            .trim()
            .parse()
            .expect("a pid"),
    );
    assert!(behind.running(), "the server behind the shim runs");
    behind
}

/// The server behind a shim, by its pid; killed when the test ends however
/// it ends, so none outlives it.
struct Behind(u32);

impl Behind {
    /// A view of the system holding the process, while it runs; an error
    /// when the system cannot be read, which says nothing of the process.
    fn process(&self) -> Result<Option<sysinfo::System>, sysinfo::Error> {
        let pid = sysinfo::Pid::from_u32(self.0);
        let mut system = sysinfo::System::new()?;
        system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[pid]),
            true,
            sysinfo::ProcessRefreshKind::nothing(),
        );
        Ok(system
            .process(pid)
            .is_some_and(|p| p.status() != sysinfo::ProcessStatus::Zombie)
            .then_some(system))
    }

    fn running(&self) -> bool {
        self.process().expect("a process table").is_some()
    }
}

impl Drop for Behind {
    fn drop(&mut self) {
        // A drop does not panic: with no process table, nothing is killed.
        if let Ok(Some(system)) = self.process()
            && let Some(process) = system.process(sysinfo::Pid::from_u32(self.0))
        {
            process.kill();
        }
    }
}
