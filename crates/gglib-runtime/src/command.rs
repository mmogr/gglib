//! Command builder and log streaming for llama-server.
//!
//! This module handles building the llama-server command and
//! capturing stdout/stderr output.

use crate::engine_env::{engine_cmd, say_removed};
use crate::llama::{LlamaServerError, resolve_llama_server};
use crate::process::{OutputTail, spawn_stream_reader};
use gglib_core::debug_switches;
use gglib_core::ports::{JinjaMode, ServerConfig};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tokio::process::Child;
use tracing::{debug, info, warn};

/// How many requests one llama-server instance serves at once.
///
/// Forced to one for the KV-cache reason given at its emission in
/// [`build_command`], and read by the admission queue so it never grants more
/// concurrent leases than the process behind them can start. The two must
/// agree: anything admitted beyond this would queue *inside* llama-server,
/// where the scheduler cannot see it and where it holds the slot's in-flight
/// count off zero for as long as it sits there — which is exactly what stops a
/// model under overlapping load from ever being swapped out.
pub(crate) const SERVER_PARALLEL: u32 = 1;

/// Whether the `GGLIB_DISABLE_MTP` environment variable requests that MTP
/// speculative-decoding flags be suppressed.
///
/// Truthy values (case-insensitive): `1`, `true`, `yes`, `on`. Anything else
/// (including unset) leaves MTP enabled.
pub(crate) fn mtp_disabled_via_env() -> bool {
    debug_switches::enabled("GGLIB_DISABLE_MTP")
}

/// Whether the `GGLIB_DISABLE_CACHE_REUSE` environment variable requests that
/// `--cache-reuse` be suppressed, even when `config.cache_reuse` is set.
///
/// Mirrors [`mtp_disabled_via_env`] exactly: a global kill switch so
/// `--cache-reuse` (numerically not bit-identical to full recompute — it
/// RoPE-shifts cached keys into new positions) can be A/B tested as a
/// suspect without editing whatever launch profile/script set it, e.g.
/// `GGLIB_DISABLE_CACHE_REUSE=1 gglib proxy --cache-reuse 256`.
pub(crate) fn cache_reuse_disabled_via_env() -> bool {
    debug_switches::enabled("GGLIB_DISABLE_CACHE_REUSE")
}

/// Select the llama-server path to use.
///
/// This function implements the "bootstrap path wins" rule:
/// 1. If a valid bootstrap path is provided, use it (authoritative)
/// 2. Otherwise, fall back to internal resolution with a warning
///
/// # Arguments
///
/// * `bootstrap_path` - Path provided by bootstrap (from resolved paths)
///
/// # Returns
///
/// The validated path to the llama-server binary.
///
/// # Errors
///
/// Returns an error if neither the bootstrap path nor the fallback resolver
/// can locate a valid llama-server binary.
fn select_llama_path(bootstrap_path: Option<&Path>) -> Result<PathBuf, LlamaServerError> {
    match bootstrap_path {
        Some(path) if path.as_os_str().is_empty() => {
            warn!("Bootstrap provided empty llama-server path, falling back to resolver");
        }
        Some(path) if path.exists() => {
            debug!("Using llama-server from bootstrap: {}", path.display());
        }
        Some(path) => warn!(
            "Bootstrap path does not exist: {}, falling back to resolver",
            path.display()
        ),
        None => warn!("No bootstrap path, falling back to internal resolver"),
    }
    llama_binary(bootstrap_path)
}

/// The llama-server a launch given `bootstrap_path` runs: that one when it
/// is there, else the resolver's ([`resolve_llama_server`]). The one rule,
/// for the spawn ([`select_llama_path`], which logs the choice) and for a
/// plan, which names the engine the launch would run.
///
/// # Errors
///
/// As [`resolve_llama_server`], when the bootstrap path is not there.
pub(crate) fn llama_binary(bootstrap_path: Option<&Path>) -> Result<PathBuf, LlamaServerError> {
    match bootstrap_path {
        Some(path) if !path.as_os_str().is_empty() && path.exists() => Ok(path.to_path_buf()),
        _ => resolve_llama_server(),
    }
}

/// Build and spawn a llama-server process.
///
/// This function:
/// 1. Selects the llama-server binary path (bootstrap path wins)
/// 2. Builds the command with all required arguments
/// 3. Spawns the process
///
/// # Arguments
///
/// * `llama_server_path` - Path to the llama-server binary from bootstrap
/// * `config` - Server configuration
/// * `port` - Allocated port to use
///
/// # Errors
///
/// Returns an error if:
/// - The llama-server binary is not found, not executable, or inaccessible
/// - The process fails to spawn for other reasons
pub(crate) fn build_and_spawn(
    llama_server_path: Option<&Path>,
    config: &ServerConfig,
    port: u16,
) -> anyhow::Result<Child> {
    // Select the binary path using bootstrap-path-wins rule
    let validated_path = select_llama_path(llama_server_path)
        .map_err(|e| {
            // Convert LlamaServerError to anyhow with full context
            match e {
                LlamaServerError::NotFound { path } => {
                    anyhow::anyhow!(
                        "llama-server binary not found at: {}\n\nPlease install llama.cpp by running:\n  gglib config llama install",
                        path.display()
                    )
                }
                LlamaServerError::NotExecutable { path } => {
                    anyhow::anyhow!(
                        "llama-server binary exists but is not executable: {}\n\nPlease check file permissions or reinstall with:\n  gglib config llama install",
                        path.display()
                    )
                }
                LlamaServerError::PermissionDenied { path } => {
                    anyhow::anyhow!(
                        "Permission denied accessing llama-server binary: {}\n\nPlease check file permissions.",
                        path.display()
                    )
                }
                LlamaServerError::PathResolution(msg) => {
                    anyhow::anyhow!("Failed to resolve llama-server path: {msg}")
                }
            }
        })?;

    let cmd = build_command(&validated_path, config, port);

    // Log the full invocation. std::process::Command exposes get_program/get_args,
    // so we log before converting to tokio::process::Command.
    info!(
        "spawning llama-server: {} {}",
        cmd.get_program().to_string_lossy(),
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    );
    say_removed(&cmd);

    // Convert to async command and attach piped stdio for log streaming.
    let mut cmd = tokio::process::Command::from(cmd);
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let child = cmd
        .spawn()
        // The system's error is kept as the source, so a launch can read
        // why with `failure_kind`.
        .map_err(|e| anyhow::Error::new(e).context("Failed to spawn llama-server"))?;

    Ok(child)
}

/// Build the `llama-server` invocation's argument list from a [`ServerConfig`].
///
/// Pure and side-effect-free (never spawns anything), so cache/MTP/reasoning
/// flag-emission logic can be tested directly against the resulting
/// [`std::process::Command`]'s `get_args()` without needing a real or fake
/// binary on disk.
pub(crate) fn build_command(
    validated_path: &Path,
    config: &ServerConfig,
    port: u16,
) -> std::process::Command {
    let mut cmd = engine_cmd(validated_path);
    // Said once per spawn, not per plan: a plan reads the same token list.
    if config.cache_reuse.is_some() && cache_reuse_disabled_via_env() {
        info!("cache-reuse suppressed via GGLIB_DISABLE_CACHE_REUSE");
    }
    if config.spec_draft_n_max.is_some() && mtp_disabled_via_env() {
        info!("MTP speculative decoding suppressed via GGLIB_DISABLE_MTP");
    }
    for token in launch_tokens(config, &port.to_string()) {
        cmd.arg(token.flag);
        if let Some(value) = token.value {
            cmd.arg(value);
        }
    }
    cmd
}

/// One argument of the command line: a flag, and the value it takes if it
/// takes one.
pub(crate) struct Token {
    pub flag: &'static str,
    pub value: Option<OsString>,
}

/// The arguments `llama-server` is started with, in order, from a
/// [`ServerConfig`]; `port` as the spawn knows it, or `0` in a plan made
/// before one is taken.
///
/// The one list the spawn and `gglib model explain` both read, so the
/// command a plan shows is the command a launch runs. Pure: nothing is
/// spawned, so each flag's emission can be asserted against the list.
pub(crate) fn launch_tokens(config: &ServerConfig, port: &str) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    with(&mut tokens, "-m", config.model_path.clone());
    with(&mut tokens, "--host", "127.0.0.1");
    with(&mut tokens, "--port", port);
    bare(&mut tokens, "--metrics");

    // Serialize concurrent requests onto a single slot.
    //
    // Recent llama.cpp builds default to `--parallel 4` with a *unified* KV
    // cache: the `-c` context tokens become a single pool shared across all 4
    // slots, not a per-request allocation. When a client (e.g. the VS Code LLM
    // Gateway) fires two chat completions concurrently against a large-context
    // model, their combined prompts can exceed that shared pool even though
    // each individually fits — llama-server then aborts BOTH with
    // "Context size has been exceeded", surfacing as an empty response.
    //
    // Forcing a single slot gives every request the full `-c` context
    // exclusively. A second concurrent request therefore has to wait, and the
    // admission queue is what makes it wait *here* rather than inside
    // llama-server: it caps in-flight requests per resident model at
    // `SERVER_PARALLEL`, so the backlog stays visible, ordered, and out of the
    // way of a model swap.
    with(&mut tokens, "--parallel", SERVER_PARALLEL.to_string());

    // Add context size if specified
    if let Some(ctx) = config.context_size {
        with(&mut tokens, "-c", ctx.to_string());
    }

    // Jinja. Both flags are emitted, and the third state emits neither.
    //
    // `--no-jinja` is not redundant with saying nothing: llama-server starts
    // with `use_jinja = true` (`common/common.h:621`) and the server example
    // never clears it, so a launch that omits the flag runs *with* jinja. Only
    // an explicit `--no-jinja` turns it off. `JinjaMode::Defer` therefore means
    // "gglib takes no position", not "off" — see `llama::args::jinja`.
    match config.jinja {
        JinjaMode::On => {
            bare(&mut tokens, "--jinja");
        }
        JinjaMode::Off => {
            bare(&mut tokens, "--no-jinja");
        }
        JinjaMode::Defer => {}
    }

    // Embedding mode. Not additive — llama-server reads `--embeddings` as
    // "restrict to only the embedding use case", so this server will refuse
    // chat completions. Resolved from the model's "embedding" tag, so the two
    // modes never collide on one model.
    if config.embeddings {
        bare(&mut tokens, "--embeddings");
    }

    // The projector, which is what gives the model image input. Without it
    // llama-server answers an image request with a 500.
    if let Some(ref projector) = config.mmproj {
        with(&mut tokens, "--mmproj", projector.clone());
    }

    // Add reasoning format if specified
    if let Some(ref format) = config.reasoning_format {
        with(&mut tokens, "--reasoning-format", format.clone());
    }

    // Add the KV cache disk slot-persistence flag if a slot-save directory is set.
    if let Some(ref slot_path) = config.slot_save_path {
        with(&mut tokens, "--slot-save-path", slot_path.clone());
    }

    // `--cache-ram`: llama-server's own host-RAM prompt cache. Deliberately
    // independent of `--slot-save-path` above — the native RAM cache is
    // useful on its own even when disk persistence is off.
    if let Some(mb) = config.cache_ram_mb {
        with(&mut tokens, "--cache-ram", mb.to_string());
    }
    // else: llama-server's own built-in default (8192 MiB) applies

    // `--cache-reuse`: min chunk size (tokens) for KV-shift cache reuse past
    // the first prefix divergence — helps a follow-up prompt whose earlier
    // messages were edited or summarized, which plain prefix matching can't
    // reuse at all. See `cache_reuse_disabled_via_env` for the kill switch.
    if let Some(n) = config.cache_reuse
        && !cache_reuse_disabled_via_env()
    {
        with(&mut tokens, "--cache-reuse", n.to_string());
    }

    // `--cache-type-k` / `--cache-type-v`: KV cache element type. Resolved
    // (default q8_0) by `build_server_config` before this point, so these
    // are set on every launch that goes through the canonical builder.
    if let Some(t) = config.cache_type_k {
        with(&mut tokens, "--cache-type-k", t.as_llama_arg());
    }
    if let Some(t) = config.cache_type_v {
        with(&mut tokens, "--cache-type-v", t.as_llama_arg());
    }

    // Add MTP speculative decoding flags if enabled
    //
    // A global kill switch — the `GGLIB_DISABLE_MTP` environment variable set
    // to a truthy value (`1`, `true`, `yes`, case-insensitive) — forces these
    // flags off even for an MTP-tagged model. This exists so speculative
    // decoding can be A/B tested as a suspect for long-context degenerate
    // generations without editing any per-model config: `GGLIB_DISABLE_MTP=1
    // gglib proxy`.
    if let Some(n) = config.spec_draft_n_max
        && !mtp_disabled_via_env()
    {
        with(&mut tokens, "--spec-type", "draft-mtp");
        with(&mut tokens, "--spec-draft-n-max", n.to_string());
        if let Some(p) = config.spec_draft_p_min {
            with(&mut tokens, "--spec-draft-p-min", p.to_string());
        }
    }

    // Memory lock. `--load-mode` is the only spelling llama.cpp accepts from
    // b10875 (ggml-org/llama.cpp#28334); `mmap+mlock` is what `--mlock` meant,
    // mmap being the default it was added to.
    if config.mlock {
        with(&mut tokens, "--load-mode", "mmap+mlock");
    }

    // Sampling. Resolves to nothing — sampling is a per-request decision that
    // travels in the request body, and a launch flag could only ever restate
    // or contradict it, while also overwriting the `/props` table ADR 0004's
    // baseline check reads. See `llama::args::sampling` for the measurement.
    //
    // Called rather than assumed. `sampler_flags()` returning an empty slice
    // is what `no_sampler_flag_may_reappear_unnoticed` asserts against, and
    // that assertion is only worth anything if the launch path is the thing
    // being asserted about. Hard-coding the absence here as a comment left the
    // guard watching a function nobody called.
    for arg in crate::llama::args::sampler_flags() {
        bare(&mut tokens, arg);
    }

    tokens
}

fn bare(tokens: &mut Vec<Token>, flag: &'static str) {
    tokens.push(Token { flag, value: None });
}

fn with(tokens: &mut Vec<Token>, flag: &'static str, value: impl Into<OsString>) {
    tokens.push(Token {
        flag,
        value: Some(value.into()),
    });
}

/// Spawn background tasks to stream stdout/stderr logs asynchronously.
///
/// The tasks read lines from the process output, log them via tracing and
/// hand them to the log manager under `port`, and keep the last of them in
/// `tail`, the server's own. They exit when the streams close.
pub(crate) fn spawn_log_readers(child: &mut Child, port: u16, tail: &OutputTail) {
    if let Some(stdout) = child.stdout.take() {
        spawn_stream_reader(stdout, port, "stdout", tail.clone());
    }

    if let Some(stderr) = child.stderr.take() {
        spawn_stream_reader(stderr, port, "stderr", tail.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal `ServerConfig` for `build_command` arg-emission tests — every
    /// cache-related field defaults off so each test only sets what it cares
    /// about.
    fn minimal_config() -> ServerConfig {
        ServerConfig {
            model_id: 1,
            model_name: "test-model".to_string(),
            model_path: PathBuf::from("/tmp/test.gguf"),
            mmproj: None,
            base_port: 9000,
            port: None,
            context_size: None,
            jinja: JinjaMode::Defer,
            reasoning_format: None,
            spec_draft_n_max: None,
            spec_draft_p_min: None,
            slot_save_path: None,
            cache_ram_mb: None,
            cache_reuse: None,
            cache_type_k: None,
            cache_type_v: None,
            mlock: false,
            embeddings: false,
        }
    }

    /// Flattened `get_args()` output, for substring/adjacency assertions
    /// without depending on exact positional indices.
    fn args_of(cmd: &std::process::Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    /// The admission queue caps in-flight requests per model at
    /// [`SERVER_PARALLEL`], so the flag llama-server is actually launched with
    /// has to be that same number. If these two ever drift apart the queue
    /// either starves a slot llama-server could have kept busy, or admits work
    /// that piles up invisibly inside it.
    #[test]
    fn parallelism_emitted_matches_what_admission_caps_at() {
        let config = minimal_config();
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);

        let idx = args
            .iter()
            .position(|a| a == "--parallel")
            .expect("--parallel is always emitted");
        assert_eq!(args[idx + 1], SERVER_PARALLEL.to_string());
    }

    /// llama-server starts with `use_jinja = true`, so an explicit jinja-off
    /// must emit `--no-jinja`: emitting nothing leaves the server running with
    /// jinja and no sign that the user's "off" was ignored.
    #[test]
    fn an_explicit_jinja_off_emits_no_jinja() {
        let config = ServerConfig {
            jinja: JinjaMode::Off,
            ..minimal_config()
        };
        let args = args_of(&build_command(
            Path::new("/fake/llama-server"),
            &config,
            5500,
        ));
        assert!(args.contains(&"--no-jinja".to_string()), "got {args:?}");
        assert!(!args.contains(&"--jinja".to_string()), "got {args:?}");
    }

    #[test]
    fn an_explicit_jinja_on_emits_jinja() {
        let config = ServerConfig {
            jinja: JinjaMode::On,
            ..minimal_config()
        };
        let args = args_of(&build_command(
            Path::new("/fake/llama-server"),
            &config,
            5500,
        ));
        assert!(args.contains(&"--jinja".to_string()), "got {args:?}");
        assert!(!args.contains(&"--no-jinja".to_string()), "got {args:?}");
    }

    /// Pinned deliberately, not incidentally. `Defer` is what an untagged
    /// model with no override resolves to, and against this llama.cpp the
    /// flagless launch runs *with* jinja. Emitting `--no-jinja` here would
    /// newly strip tool-call templating and template kwargs from every
    /// non-agent model — a real behaviour change, and this test is what makes
    /// it visible if anyone tries.
    #[test]
    fn a_deferred_jinja_emits_neither_flag() {
        let config = minimal_config();
        assert_eq!(config.jinja, JinjaMode::Defer);
        let args = args_of(&build_command(
            Path::new("/fake/llama-server"),
            &config,
            5500,
        ));
        assert!(!args.contains(&"--jinja".to_string()), "got {args:?}");
        assert!(!args.contains(&"--no-jinja".to_string()), "got {args:?}");
    }

    #[test]
    fn embeddings_flag_omitted_by_default() {
        let config = minimal_config();
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        assert!(!args_of(&cmd).contains(&"--embeddings".to_string()));
    }

    #[test]
    fn embeddings_config_emits_the_flag() {
        let config = ServerConfig {
            embeddings: true,
            ..minimal_config()
        };
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        assert!(args_of(&cmd).contains(&"--embeddings".to_string()));
    }

    #[test]
    fn cache_ram_and_cache_reuse_omitted_by_default() {
        let config = minimal_config();
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);
        assert!(!args.contains(&"--cache-ram".to_string()));
        assert!(!args.contains(&"--cache-reuse".to_string()));
        assert!(!args.contains(&"--slot-save-path".to_string()));
    }

    #[test]
    fn cache_ram_mb_emits_flag_without_slot_save_path() {
        let config = ServerConfig {
            cache_ram_mb: Some(16384),
            ..minimal_config()
        };
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);
        assert!(!args.contains(&"--slot-save-path".to_string()));
        let idx = args
            .iter()
            .position(|a| a == "--cache-ram")
            .expect("--cache-ram should be present");
        assert_eq!(args[idx + 1], "16384");
    }

    #[test]
    fn slot_save_path_without_cache_ram_mb_omits_flag() {
        let config = ServerConfig {
            slot_save_path: Some(PathBuf::from("/tmp/slots")),
            ..minimal_config()
        };
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);
        assert!(
            !args.contains(&"--cache-ram".to_string()),
            "--cache-ram should be omitted when cache_ram_mb is None (llama-server default applies)"
        );
    }

    #[test]
    fn cache_ram_mb_overrides_legacy_default_even_with_slot_save_path_set() {
        let config = ServerConfig {
            slot_save_path: Some(PathBuf::from("/tmp/slots")),
            cache_ram_mb: Some(8000),
            ..minimal_config()
        };
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);
        let idx = args
            .iter()
            .position(|a| a == "--cache-ram")
            .expect("--cache-ram should be present");
        assert_eq!(args[idx + 1], "8000");
    }

    #[test]
    fn cache_reuse_emits_flag_when_set() {
        let config = ServerConfig {
            cache_reuse: Some(256),
            ..minimal_config()
        };
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);
        let idx = args
            .iter()
            .position(|a| a == "--cache-reuse")
            .expect("--cache-reuse should be present");
        assert_eq!(args[idx + 1], "256");
    }

    #[test]
    fn cache_type_k_and_v_omitted_by_default() {
        let config = minimal_config();
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);
        assert!(!args.contains(&"--cache-type-k".to_string()));
        assert!(!args.contains(&"--cache-type-v".to_string()));
    }

    #[test]
    fn cache_type_k_and_v_emit_their_llama_arg_names() {
        let config = ServerConfig {
            cache_type_k: Some(gglib_core::cache_config::KvCacheType::Q8_0),
            cache_type_v: Some(gglib_core::cache_config::KvCacheType::F16),
            ..minimal_config()
        };
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);
        let k_idx = args
            .iter()
            .position(|a| a == "--cache-type-k")
            .expect("--cache-type-k should be present");
        assert_eq!(args[k_idx + 1], "q8_0");
        let v_idx = args
            .iter()
            .position(|a| a == "--cache-type-v")
            .expect("--cache-type-v should be present");
        assert_eq!(args[v_idx + 1], "f16");
    }

    /// Test that a valid bootstrap path is used directly.
    #[test]
    fn test_select_llama_path_uses_valid_bootstrap_path() {
        let temp_dir = tempfile::tempdir().unwrap();
        let binary_path = gglib_test_proc::install(temp_dir.path(), "llama-server", "");

        let result = select_llama_path(Some(&binary_path));
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), binary_path);
    }

    /// Test that None bootstrap path triggers fallback.
    #[test]
    fn test_select_llama_path_none_triggers_fallback() {
        gglib_core::paths::isolate_data_root();
        let result = select_llama_path(None);
        // Fallback will either succeed (if llama-server is installed) or fail
        // We just verify the function doesn't panic and returns a Result
        let _ = result;
    }

    /// Test that an invalid bootstrap path triggers fallback.
    #[test]
    fn test_select_llama_path_invalid_triggers_fallback() {
        gglib_core::paths::isolate_data_root();
        let nonexistent = PathBuf::from("/nonexistent/path/llama-server");
        let result = select_llama_path(Some(&nonexistent));
        // Should attempt fallback (which may succeed or fail)
        let _ = result;
    }

    /// Test that `build_and_spawn` prefers the injected path when present:
    /// the program there is the one started, with the launch's arguments.
    #[tokio::test]
    async fn test_build_and_spawn_prefers_bootstrap_path() {
        let temp_dir = tempfile::tempdir().unwrap();
        let argv = temp_dir.path().join("argv");
        // A stand-in that records its arguments and exits.
        let binary_path = gglib_test_proc::install(
            temp_dir.path(),
            "llama-server",
            &format!("argv {}", argv.display()),
        );

        let config = ServerConfig {
            port: Some(8080),
            ..minimal_config()
        };

        let mut child = build_and_spawn(Some(&binary_path), &config, 8080)
            .expect("build_and_spawn should succeed with valid bootstrap path");

        let status = tokio::time::timeout(std::time::Duration::from_secs(30), child.wait())
            .await
            .expect("the stand-in exits")
            .expect("the child is waited for");
        assert!(status.success(), "{status}");
        let started_with = std::fs::read_to_string(&argv).expect("the stand-in at the path ran");
        assert!(
            started_with.lines().any(|arg| arg == "8080"),
            "{started_with}"
        );
    }

    /// ADR 0003/0004's invariant, asserted against the command line every
    /// launch surface actually funnels through.
    ///
    /// `no_sampler_flag_may_reappear_unnoticed` in `llama::args::sampling`
    /// asserts the same thing one level up, against `sampler_flags()` and
    /// `gglib_proxy::props::SAMPLER_LAUNCH_FLAGS_PASSED`. This is the half
    /// that catches someone appending `--temp` here directly, which that one
    /// structurally cannot see.
    ///
    /// Every sampler flag overwrites the field it names in
    /// `default_generation_settings`, so one reappearing does not merely
    /// duplicate what the request body already carries — it blinds the
    /// baseline check by making it read gglib's own value back.
    #[test]
    fn no_sampler_flag_reaches_the_command_line() {
        let config = minimal_config();
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);

        for flag in [
            "--temp",
            "--top-p",
            "--top-k",
            "--min-p",
            "--repeat-penalty",
            "--presence-penalty",
            "--dry-multiplier",
            "-n",
        ] {
            assert!(
                !args.contains(&flag.to_string()),
                "{flag} must not be passed at launch; sampling travels in the \
                 request body and a launch flag masks /props (ADR 0004 finding 1). \
                 Args were: {args:?}"
            );
        }
    }

    #[test]
    fn mlock_omitted_by_default() {
        let config = minimal_config(); // mlock defaults to false
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);
        assert!(
            !args.contains(&"--load-mode".to_string()),
            "--load-mode should not be present by default"
        );
    }

    #[test]
    fn mlock_emits_load_mode_when_enabled() {
        let config = ServerConfig {
            mlock: true,
            ..minimal_config()
        };
        let cmd = build_command(Path::new("/fake/llama-server"), &config, 5500);
        let args = args_of(&cmd);
        let at = args
            .iter()
            .position(|a| a == "--load-mode")
            .expect("--load-mode should be present when enabled");
        assert_eq!(args.get(at + 1).map(String::as_str), Some("mmap+mlock"));
    }
}

#[cfg(test)]
#[path = "command_projector_tests.rs"]
mod projector_tests;

#[cfg(test)]
#[path = "command_argv_tests.rs"]
mod argv_tests;
