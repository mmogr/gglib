//! What `llama-bench` is run with of the environment gglib was started with,
//! and what the log says of it.
//!
//! Environment variables are process-wide, and this crate denies `unsafe`,
//! which edition 2024 requires to set one. So the parent re-runs this binary
//! for the child test with one exported, chosen by name and by a variable
//! only the parent sets; the parent fails on a missing marker if a rename
//! leaves the child unrun.

use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use gglib_core::utils::process::cmd;

use super::{PerfConfig, bench_command, run_bench};

/// The child's path in this test binary.
const CHILD: &str = "benchmark::perf::perf_tests::the_child_reads_the_command";

/// Set by the parent for the child alone.
const CHILD_ENV: &str = "GGLIB_PERF_ENV_CHILD";

/// Printed by the child once every check in it has passed.
const MARKER: &str = "LLAMA-BENCH-IS-NOT-GIVEN-THE-SHELL-S-OPTIONS";

#[test]
fn llama_bench_is_given_none_of_the_shell_s_options() {
    let mut command = cmd(std::env::current_exe().expect("this test binary"));
    // Names of this test's own shell are not the child's.
    for (name, _) in std::env::vars_os() {
        let upper = name.to_string_lossy().to_ascii_uppercase();
        if ["LLAMA_", "MTMD_", "AIP_"]
            .iter()
            .any(|start| upper.starts_with(start))
        {
            command.env_remove(name);
        }
    }
    let out = command
        .args(["--exact", CHILD, "--nocapture", "--test-threads=1"])
        .env(CHILD_ENV, "1")
        .env("LLAMA_ARG_N_GPU_LAYERS", "0")
        .env("GGML_METAL_NO_RESIDENCY", "1")
        .output()
        .expect("re-run this binary for the child test");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains(MARKER), "{stdout}\n{stderr}");
}

/// A log the child reads back.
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

/// Run by the parent above.
#[tokio::test]
async fn the_child_reads_the_command() {
    if std::env::var_os(CHILD_ENV).is_none() {
        println!("not the parent's child run: nothing to check");
        return;
    }
    assert!(std::env::var_os("LLAMA_ARG_N_GPU_LAYERS").is_some());

    let config = PerfConfig {
        model_ids: vec![1],
        pp_tokens: 512,
        tg_tokens: 128,
        repetitions: 3,
    };
    let command = bench_command(Path::new("/e/llama-bench"), Path::new("/m/a.gguf"), &config);

    let changed = |name: &str| command.get_envs().find(|(n, _)| *n == OsStr::new(name));
    assert_eq!(
        changed("LLAMA_ARG_N_GPU_LAYERS"),
        Some((OsStr::new("LLAMA_ARG_N_GPU_LAYERS"), None)),
        "llama-bench is given the variable"
    );
    assert_eq!(changed("GGML_METAL_NO_RESIDENCY"), None);
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(
        args,
        [
            "-m",
            "/m/a.gguf",
            "-p",
            "512",
            "-n",
            "128",
            "-r",
            "3",
            "-o",
            "json"
        ]
    );

    let log = Captured::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let listening = tracing::subscriber::set_default(subscriber);
    let ran = run_bench(
        Path::new("/nonexistent/llama-bench"),
        Path::new("/m/a.gguf"),
        &config,
    )
    .await;
    drop(listening);
    assert!(ran.is_err(), "{ran:?}");
    let text = String::from_utf8_lossy(&log.0.lock().expect("the log")).into_owned();
    assert_eq!(text.matches("LLAMA_ARG_N_GPU_LAYERS").count(), 1, "{text}");
    assert!(text.contains(" WARN "), "{text}");
    println!("{MARKER}");
}
