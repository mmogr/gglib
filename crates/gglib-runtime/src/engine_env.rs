//! The command an engine's program is run with, and what of gglib's own
//! environment it is given.
//!
//! llama-server takes an option, a key, a port or a role from any of over
//! 160 environment variables, so a variable exported for another program
//! would change what a launch does: `LLAMA_ARG_TOOLS=all` opens a shell to
//! whoever can reach the port, and `LLAMA_API_KEY` makes the engine refuse
//! gglib. An engine is given its options by gglib, on its command line, and
//! none by the shell gglib was started from.
//!
//! [`engine_cmd`] is the one constructor: the two launches, the `--version`
//! probes, `llama-bench` and the contract recorder all run an engine through
//! it. `engine_env_sites_tests.rs` fails when a line that starts a program is
//! added and not listed there as starting no engine, and says what it cannot
//! see. It is
//! [`gglib_core::utils::process::cmd`] with the variables below taken out
//! (ADR 0030).

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use gglib_core::utils::process::cmd;
use tracing::warn;

/// The beginnings of the names no engine is given, unless [`KEPT`] names one.
///
/// Read from llama-server's source at b12359 and b12774: each `set_env` of
/// `common/arg.cpp`, and each `getenv` of `common/`, `src/`, `tools/server`
/// and `tools/mtmd`. A variable goes when it can change what a launch does,
/// or what leaves the process. sd-server takes no option from its
/// environment.
///
/// A whole beginning is taken, not a list of names, so a variable a later
/// engine reads is out before anyone has read its source.
const REMOVED: [&str; 3] = [
    // Every option (`LLAMA_ARG_*`, `LLAMA_ARG_NO_*`) and the key
    // (`LLAMA_API_KEY`); the role of a router's child and what its children
    // run (`LLAMA_SERVER_ROUTER_PORT`, `LLAMA_SERVER_CHILD_ROLE`,
    // `LLAMA_APP_CMD`); the guard on private addresses
    // (`LLAMA_SERVER_DEBUG_PROXY_ALLOW_PRIVATE`); the marker that stands for
    // a picture, random so that no prompt's text can be one
    // (`LLAMA_MEDIA_MARKER`); prompt text in `/slots` and in the log
    // (`LLAMA_SERVER_SLOTS_DEBUG`, `LLAMA_SERVER_SLOTS_N_DIFF`,
    // `LLAMA_BATCH_DEBUG`); a file written at a path
    // (`LLAMA_MOE_CACHE_TRACE`); another calculation, so another answer
    // (`LLAMA_MOE_RANDOM_ROUTING`, `LLAMA_ATTN_ROT_DISABLE`).
    "LLAMA_",
    // The device a picture is read on, which is an option of its own, and a
    // dump of what was read in it, to the log or to a file
    // (`MTMD_DEBUG_EMBEDDINGS`).
    "MTMD_",
    // Vertex AI's, which move the port and the health route, and answer chat
    // at a route of their own.
    "AIP_",
];

/// The names an engine is given although llama-server reads them, each with
/// why it changes nothing a launch does.
///
/// What a driver, a backend or a person needs is not here: `PATH`, `HOME`,
/// the proxies, and the names that begin `GGML_`, `CUDA_`, `HIP_`, `VK_`,
/// `MTL_`, `HF_` and `SD_` begin like nothing in [`REMOVED`].
const KEPT: [(&str, &str); 4] = [
    (
        "HF_TOKEN",
        "sent to the model hub only for a repository: gglib's command line names files, and a \
         repository in a `config.ini` is that file's own choice",
    ),
    ("LLAMA_CACHE", "the folder downloads are kept in"),
    (
        "LLAMA_GRAPH_REUSE_DISABLE",
        "a way round a backend's fault: the same answer, more slowly",
    ),
    (
        "LLAMA_KV_ROWS_DISABLE",
        "a way round a backend's fault: the same answer by another kernel",
    ),
];

/// Whether an engine is not given the variable `name`.
///
/// `any_case` compares it without its case, as Windows compares names.
fn is_removed(name: &str, any_case: bool) -> bool {
    let name = if any_case {
        name.to_ascii_uppercase()
    } else {
        name.to_owned()
    };
    REMOVED.iter().any(|start| name.starts_with(start))
        && !KEPT.iter().any(|(kept, _)| *kept == name)
}

/// A command that runs the engine program `program`, an engine's server or
/// one of its tools, without the variables of gglib's own environment an
/// engine takes an option from.
///
/// A variable the caller sets on the command afterwards is given. Nothing is
/// logged here: a launch says what was left out with [`say_removed`], and a
/// probe says nothing.
pub fn engine_cmd(program: impl AsRef<OsStr>) -> Command {
    let mut command = cmd(program);
    for (name, _) in std::env::vars_os() {
        if is_removed(&name.to_string_lossy(), cfg!(windows)) {
            command.env_remove(name);
        }
    }
    command
}

/// Log the names of the variables `command` runs without, and never a value.
///
/// A launch's one line for them, and no line when there are none. A warning,
/// so it is in the daemon's log and on its console, where a person who
/// exported one for gglib looks.
pub fn say_removed(command: &Command) {
    if let Some(line) = removed_line(command) {
        warn!("{line}");
    }
}

/// What [`say_removed`] says of `command`; `None` when it is given everything.
fn removed_line(command: &Command) -> Option<String> {
    let names: Vec<_> = command
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| name.to_string_lossy())
        .collect();
    if names.is_empty() {
        return None;
    }
    let program = Path::new(command.get_program())
        .file_stem()
        .unwrap_or_else(|| command.get_program());
    Some(format!(
        "{} was not given {}: gglib keeps these from an engine. Use gglib's own setting where there is one; a driver's variables, such as CUDA_VISIBLE_DEVICES, are still given",
        program.to_string_lossy(),
        names.join(", ")
    ))
}

#[cfg(test)]
#[path = "engine_env_tests.rs"]
mod engine_env_tests;

#[cfg(test)]
#[path = "engine_env_sites_tests.rs"]
mod engine_env_sites_tests;

#[cfg(test)]
#[path = "engine_env_spawn_tests.rs"]
pub(crate) mod engine_env_spawn_tests;
