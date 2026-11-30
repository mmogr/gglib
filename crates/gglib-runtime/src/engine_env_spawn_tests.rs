//! What an engine's program is given of the environment gglib was started
//! with, at each place this crate runs one.
//!
//! Environment variables are process-wide, and this crate denies `unsafe`,
//! which edition 2024 requires to set one. So each check runs in a child: the
//! parent re-runs this binary for one test with the variables exported, and
//! that test starts a stand-in engine through gglib's own code. The stand-in
//! writes the names of the variables it was given, so what is read is what
//! reached the program.
//!
//! A child is chosen by name and by a variable only its parent sets, so an
//! ordinary run of it checks nothing, and its parent fails on a missing
//! marker if a rename leaves it unrun.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gglib_core::domain::{ComponentRole, ImageFamily, ModelComponent};
use gglib_core::paths::LLAMA_INSTALL_COMMAND;
use gglib_core::ports::ServerConfig;
use gglib_core::utils::process::cmd;

use crate::sd::SdServerConfig;

/// Set by a parent for its child alone.
const CHILD_ENV: &str = "GGLIB_ENGINE_ENV_CHILD";

/// Printed by a child once every check in it has passed.
pub(crate) const MARKER: &str = "THE-ENGINE-WAS-GIVEN-WHAT-IT-SHOULD-BE";

/// The value the parent exports for each removed variable: a log must never
/// hold it.
const VALUE: &str = "7319-exported-by-the-parent";

/// Exported by the parent, and given to no engine.
const REMOVED: [&str; 14] = [
    "AIP_HTTP_PORT",
    "AIP_MODE",
    "LLAMA_API_KEY",
    "LLAMA_APP_CMD",
    "LLAMA_ARG_NO_JINJA",
    "LLAMA_ARG_TOOLS",
    "LLAMA_MEDIA_MARKER",
    "LLAMA_MOE_CACHE_TRACE",
    "LLAMA_SERVER_CHILD_ROLE",
    "LLAMA_SERVER_ROUTER_PORT",
    "LLAMA_SERVER_SLOTS_DEBUG",
    "LLAMA_SERVER_SLOTS_N_DIFF",
    "MTMD_BACKEND_DEVICE",
    "MTMD_DEBUG_EMBEDDINGS",
];

/// Exported by the parent in this case, which Windows does not read: there it
/// is a removed name, and elsewhere it is another program's variable.
const MIXED: &str = "Llama_Arg_Host";

/// Exported by the parent, and given to every engine.
const GIVEN: [&str; 9] = [
    "CUDA_VISIBLE_DEVICES",
    "GGML_METAL_NO_RESIDENCY",
    "GGML_VK_VISIBLE_DEVICES",
    "HF_TOKEN",
    "LLAMA_CACHE",
    "LLAMA_GRAPH_REUSE_DISABLE",
    "LLAMA_KV_ROWS_DISABLE",
    "NO_PROXY",
    "SD_VK_DEVICE",
];

/// Re-run this binary for the test at `child` with the variables exported,
/// and no others of their beginnings from this test's own shell, and hold it to passing and to printing [`MARKER`].
pub(crate) fn assert_the_child_passes(child: &str) {
    let mut command = cmd(std::env::current_exe().expect("this test binary"));
    command
        .args(["--exact", child, "--nocapture", "--test-threads=1"])
        .env(CHILD_ENV, "1");
    for (name, _) in std::env::vars_os() {
        let upper = name.to_string_lossy().to_ascii_uppercase();
        if ["LLAMA_", "MTMD_", "AIP_"]
            .iter()
            .any(|start| upper.starts_with(start))
        {
            command.env_remove(name);
        }
    }
    for name in REMOVED {
        command.env(name, VALUE);
    }
    command.env(MIXED, VALUE);
    for name in GIVEN {
        command.env(name, "0");
    }
    let out = command.output().expect("re-run this binary for the child");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(
        stdout.contains(MARKER),
        "{child} never reported its checks:\n{stdout}\n{stderr}"
    );
}

/// Whether this is a parent's run of a child, with the variables exported:
/// every one of them, or what the child checks would prove nothing.
pub(crate) fn this_is_the_child() -> bool {
    if std::env::var_os(CHILD_ENV).is_none() {
        println!("not the parent's child run: nothing to check");
        return false;
    }
    for name in REMOVED.iter().chain(&GIVEN) {
        assert!(std::env::var_os(name).is_some(), "{name} is not exported");
    }
    true
}

/// A stand-in engine that writes the names it was given to `<dir>/<name>.env`
/// and then follows `then`.
fn stand_in(dir: &Path, name: &str, then: &str) -> PathBuf {
    let names = dir.join(format!("{name}.env"));
    gglib_test_proc::install(dir, name, &format!("env {}\n{then}\n", names.display()))
}

/// The stand-in `name` in `dir` ran, and was given every variable it should
/// be and none it should not.
fn assert_given_what_it_should_be(dir: &Path, name: &str) {
    let path = dir.join(format!("{name}.env"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
    let given = |variable: &&&str| text.lines().any(|line| line == **variable);
    let reached: Vec<_> = REMOVED.iter().filter(given).collect();
    assert!(reached.is_empty(), "{name} was given {reached:?}");
    let missing: Vec<_> = GIVEN.iter().filter(|v| !given(v)).collect();
    assert!(missing.is_empty(), "{name} was not given {missing:?}");
    assert_eq!(
        given(&&MIXED),
        !cfg!(windows),
        "{MIXED}, which Windows reads as a removed name and nothing else does"
    );
    std::fs::remove_file(path).expect("the names are read once");
}

/// A log a test reads back.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("the log").write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Captured {
    /// The log, emptied, once `during` has run.
    fn of<T>(during: impl FnOnce() -> T) -> (T, String) {
        let log = Self::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        let ran = tracing::subscriber::with_default(subscriber, during);
        let text = String::from_utf8_lossy(&log.0.lock().expect("the log")).into_owned();
        (ran, text)
    }
}

/// `log` names every removed variable, each once, in one line at the level
/// the daemon's log and its console both show, and holds no value.
fn assert_says_the_names_once(log: &str, engine: &str) {
    let opening = format!("{engine} was not given ");
    let lines: Vec<&str> = log.lines().filter(|l| l.contains(&opening)).collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(lines[0].contains(" WARN "), "{log}");
    let (_, rest) = lines[0].split_once(&opening).expect("the line");
    let (names, _) = rest.split_once(": ").expect("the names end");
    let mut said: Vec<&str> = names.split(", ").collect();
    said.sort_unstable();
    let mut removed = REMOVED.to_vec();
    if cfg!(windows) {
        removed.push(MIXED);
        removed.sort_unstable();
    }
    assert_eq!(said, removed, "{log}");
    assert!(!log.contains(VALUE), "a value in:\n{log}");
}

#[test]
fn a_launch_gives_an_engine_none_of_the_shell_s_options_and_says_so() {
    assert_the_child_passes("engine_env::engine_env_spawn_tests::the_child_launches_both_engines");
}

/// Run by the parent above.
#[tokio::test]
async fn the_child_launches_both_engines() {
    if !this_is_the_child() {
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    let model = dir.path().join("model.gguf");

    let llama = stand_in(dir.path(), "llama-server", "exit 0");
    let config = ServerConfig::new(1, "qwen".to_owned(), model.clone(), 19_301);
    let (child, log) =
        Captured::of(|| crate::command::build_and_spawn(Some(&llama), &config, 19_301));
    child
        .expect("llama-server starts")
        .wait()
        .await
        .expect("it exits");
    assert_given_what_it_should_be(dir.path(), "llama-server");
    assert_says_the_names_once(&log, "llama-server");

    let sd = stand_in(dir.path(), "sd-server", "exit 0");
    let config = SdServerConfig {
        model_id: 2,
        model_name: "flux".to_owned(),
        model_path: model,
        family: ImageFamily::Flux1,
        components: vec![ModelComponent {
            role: ComponentRole::Vae,
            path: PathBuf::from("/models/ae.safetensors"),
        }],
        port: None,
    };
    let (child, log) = Captured::of(|| crate::sd::build_and_spawn_sd(&sd, &config, 19_302));
    child
        .expect("sd-server starts")
        .wait()
        .await
        .expect("it exits");
    assert_given_what_it_should_be(dir.path(), "sd-server");
    assert_says_the_names_once(&log, "sd-server");

    println!("{MARKER}");
}

#[test]
fn a_version_probe_gives_an_engine_none_of_the_shell_s_options_and_says_nothing() {
    assert_the_child_passes(
        "engine_env::engine_env_spawn_tests::the_child_asks_both_engines_their_version",
    );
}

/// Run by the parent above.
#[test]
fn the_child_asks_both_engines_their_version() {
    if !this_is_the_child() {
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    let banner = "eprint version: 12359 (b1b770d)";
    let wait = Duration::from_secs(30);

    for engine in ["llama-server", "sd-server"] {
        let path = stand_in(dir.path(), engine, banner);
        let (checked, log) =
            Captured::of(|| crate::engine::validate_binary(&path, LLAMA_INSTALL_COMMAND, wait));
        assert!(checked.is_ok(), "{checked:?}");
        assert_given_what_it_should_be(dir.path(), engine);
        let said = REMOVED.iter().find(|name| log.contains(**name));
        assert_eq!(said, None, "{log}");
    }

    let path = stand_in(dir.path(), "llama-server", banner);
    let (probed, log) = Captured::of(|| crate::llama::runtime_probe::probe(&path));
    assert_eq!(probed.build, Some(12_359));
    assert_given_what_it_should_be(dir.path(), "llama-server");
    let said = REMOVED.iter().find(|name| log.contains(**name));
    assert_eq!(said, None, "{log}");

    println!("{MARKER}");
}
