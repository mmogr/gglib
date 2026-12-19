//! `gglib model remove` and `gglib model upgrade` against a model that is
//! being served, run as a person runs them: the built binary, over a library
//! on disk.
//!
//! A command is a process apart from whatever serves the model, so what
//! it knows of a server is the pid file kept for it under the data root.
//! Each test has a data root of its own in a temporary directory and writes
//! the pid files there itself.
//!
//! No llama-server runs. A pid file counts while its pid is a running
//! llama-server of the data root's, which is asked of the pid's executable,
//! so the server here is the stand-in program (`gglib-test-proc`), installed
//! at the root's llama-server path and told to sleep.

#[path = "support/library.rs"]
mod library;

use gglib_core::utils::process::cmd;
use std::path::{Path, PathBuf};
use std::process::{Child, Output, Stdio};

use library::{data_root, gglib, library, resource_root, run, write_gguf};

/// What `gglib model remove` prints when it removes the library's one model
/// without asking.
const REMOVED: &str = "✓ Model 'qwen.Q8_0' (ID 1) successfully removed from database.\n";

/// What it says instead when that model is being served on port 9001.
const REFUSED: &str = "Model 'qwen.Q8_0' (ID 1) is being served by a llama-server on port 9001, \
     so it was not removed.\n\
     Stop it first, in the gglib app or with `gglib daemon stop` (which stops \
     the daemon and every model it is serving), then remove it.";

/// What `gglib model upgrade` says of that model then, in `ModelOps`' words.
const NOT_UPGRADED: &str =
    "conflict: Model 'qwen.Q8_0' is being served on port 9001. Stop its server first.";

/// A running [`llama_server`], which `gglib` takes for a llama-server of
/// the root it was installed under. Stopped when dropped.
struct StandIn(Child);

impl StandIn {
    fn start(server: &Path) -> Self {
        Self(
            cmd(server)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("the stand-in starts"),
        )
    }

    fn pid(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Where the library in `root` keeps its llama-server.
fn llama_bin(root: &Path) -> PathBuf {
    resource_root(root).join(".llama").join("bin")
}

/// Install a stand-in at the llama-server path of the library in `root`
/// that sleeps, so that running it is, to `gglib` there, a running
/// llama-server of its own.
fn llama_server(root: &Path) -> PathBuf {
    let bin = llama_bin(root);
    std::fs::create_dir_all(&bin).expect("the bin directory");
    gglib_test_proc::install(&bin, "llama-server", "sleep 120")
}

/// Record under `root`, as whatever starts a server records it, that model
/// 1 is served by `pid` on port 9001: a file named for the model, holding
/// the pid and then the port.
fn record_a_server(root: &Path, pid: u32) {
    let pids = data_root(root).join("pids");
    std::fs::create_dir_all(&pids).expect("the pid directory");
    std::fs::write(pids.join("1.pid"), format!("{pid}\n9001\n")).expect("the pid file");
}

/// The pid of a process that has run and been reaped, so it names nothing:
/// a stand-in with no instructions, which exits at once.
fn pid_of_a_process_that_is_gone() -> u32 {
    let dir = tempfile::tempdir().expect("a directory for it");
    let ends = gglib_test_proc::install(dir.path(), "ends", "");
    let mut child = cmd(ends).spawn().expect("the stand-in starts");
    let pid = child.id();
    child.wait().expect("it ends");
    pid
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Whether the library in `root` still holds model 1.
fn holds_the_model(root: &Path) -> bool {
    run(root, &["model", "inspect", "1"], "").status.success()
}

/// Asked or not: `--yes` skips the question, and does not stop a server
/// or remove a model from under one. Nothing is asked either way, since a
/// removal that would be refused is refused first.
#[test]
fn a_model_served_under_this_data_root_is_refused_and_told_how_to_stop_it() {
    let root = tempfile::tempdir().expect("temp data dir");
    let weights = library(root.path());
    let server = StandIn::start(&llama_server(root.path()));
    record_a_server(root.path(), server.pid());

    for args in [
        &["model", "remove", "1", "--yes"][..],
        &["model", "remove", "1"],
        &["model", "remove", "qwen.Q8_0"],
    ] {
        let out = run(root.path(), args, "");

        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert!(stderr(&out).contains(REFUSED), "{args:?}: {}", stderr(&out));
        assert_eq!(stdout(&out), "", "{args:?}");
        assert!(weights.exists(), "{args:?}: the refusal took the file");
    }

    // The row is as it was, and `inspect` reads the same record.
    let inspected = gglib(root.path(), &["model", "inspect", "1"], "");
    assert!(
        inspected.contains("  Serving        : yes (port 9001)\n"),
        "{inspected}"
    );

    // Stopped, it is removed as any model is.
    drop(server);
    let removed = gglib(root.path(), &["model", "remove", "1", "--yes"], "");
    assert_eq!(removed, REMOVED);
    assert!(!holds_the_model(root.path()));
}

/// A server is one model's. Another model in the same library is removed
/// as it is when nothing is being served.
#[test]
fn a_server_for_one_model_does_not_block_the_removal_of_another() {
    let root = tempfile::tempdir().expect("temp data dir");
    library(root.path());
    let second = write_gguf(root.path(), "phi.Q4_0.gguf");
    gglib(
        root.path(),
        &[
            "model",
            "add",
            second.to_str().unwrap(),
            "--param-count",
            "4",
        ],
        "",
    );
    let server = StandIn::start(&llama_server(root.path()));
    record_a_server(root.path(), server.pid());

    let removed = gglib(root.path(), &["model", "remove", "2", "--yes"], "");
    let refused = run(root.path(), &["model", "remove", "1", "--yes"], "");

    assert_eq!(
        removed,
        "✓ Model 'phi.Q4_0' (ID 2) successfully removed from database.\n"
    );
    assert!(stderr(&refused).contains(REFUSED), "{}", stderr(&refused));
    assert!(holds_the_model(root.path()));
}

/// A pid file outlives a server that was killed. Its process is gone, and
/// the model is removed as one that is not served.
#[test]
fn a_record_whose_process_is_gone_does_not_block_a_removal() {
    let root = tempfile::tempdir().expect("temp data dir");
    library(root.path());
    llama_server(root.path());
    record_a_server(root.path(), pid_of_a_process_that_is_gone());

    let removed = gglib(root.path(), &["model", "remove", "1", "--yes"], "");

    assert_eq!(removed, REMOVED);
    assert!(!holds_the_model(root.path()));
}

/// A stale record's pid can since have gone to anything. This test's own
/// process is running, and is not the root's llama-server.
#[test]
fn a_record_whose_pid_is_another_program_does_not_block_a_removal() {
    let root = tempfile::tempdir().expect("temp data dir");
    library(root.path());
    llama_server(root.path());
    record_a_server(root.path(), std::process::id());

    let removed = gglib(root.path(), &["model", "remove", "1", "--yes"], "");

    assert_eq!(removed, REMOVED);
    assert!(!holds_the_model(root.path()));
}

/// Two data roots, each with a model 1, and one server, recorded under
/// `there`. Both take it for a llama-server of their own, since `here`'s
/// llama.cpp folder is a link to `there`'s, so only where it is recorded
/// tells them apart: `here` removes its model 1, and `there` refuses to
/// remove its own.
#[test]
fn a_server_recorded_under_another_data_root_does_not_block_a_removal_here() {
    let here = tempfile::tempdir().expect("temp data dir");
    let there = tempfile::tempdir().expect("temp data dir");
    for root in [here.path(), there.path()] {
        library(root);
    }
    let server = StandIn::start(&llama_server(there.path()));
    let shared = llama_bin(here.path());
    std::fs::create_dir_all(shared.parent().expect("its parent")).expect("the folder above it");
    gglib_core::paths::link_folder(llama_bin(there.path()), &shared);
    record_a_server(there.path(), server.pid());

    let removed = gglib(here.path(), &["model", "remove", "1", "--yes"], "");
    let refused = run(there.path(), &["model", "remove", "1", "--yes"], "");

    assert_eq!(removed, REMOVED);
    assert!(!holds_the_model(here.path()));
    assert!(stderr(&refused).contains(REFUSED), "{}", stderr(&refused));
    assert!(holds_the_model(there.path()));
}

/// An upgrade replaces a model's file, so it is refused as a removal is,
/// and before anything else: with `--yes` or without, nothing is printed
/// but the refusal.
///
/// Stopped, the same command gets as far as an upgrade of this model can.
/// It was added from a file, so it has no repository, which is settled
/// before the Hub is asked anything.
#[test]
fn an_upgrade_of_a_model_served_under_this_data_root_is_refused_first() {
    let root = tempfile::tempdir().expect("temp data dir");
    library(root.path());
    let server = StandIn::start(&llama_server(root.path()));
    record_a_server(root.path(), server.pid());

    for args in [
        &["model", "upgrade", "1", "--yes"][..],
        &["model", "upgrade", "1"],
    ] {
        let out = run(root.path(), args, "");

        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", stderr(&out));
        assert!(
            stderr(&out).contains(NOT_UPGRADED),
            "{args:?}: {}",
            stderr(&out)
        );
        assert_eq!(stdout(&out), "", "{args:?}");
    }

    drop(server);
    let out = run(root.path(), &["model", "upgrade", "1", "--yes"], "");
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("'qwen.Q8_0' did not come from HuggingFace"),
        "{}",
        stderr(&out)
    );
    assert!(!stderr(&out).contains(NOT_UPGRADED), "{}", stderr(&out));
}
