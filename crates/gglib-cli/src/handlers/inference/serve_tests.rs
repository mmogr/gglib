use clap::Parser as _;
use gglib_core::Settings;
use gglib_core::ports::PinnedSpec;
use gglib_core::server_config::{
    CtxSizeArg, ServerConfigOptions, parse_ctx_size_flag, resolve_context_size,
};
use gglib_runtime::unified_server_config::{GlobalDefaults, UnifiedServerConfig};
use std::path::PathBuf;

use super::start_body;
use crate::commands::Commands;
use crate::daemon_client::StartProxyBody;
use crate::handlers::inference::proxy::tests::started;
use crate::parser::Cli;

/// Mirrors how `execute` assembles its config, minus the I/O.
fn unified(explicit: ServerConfigOptions, globals: GlobalDefaults) -> UnifiedServerConfig {
    UnifiedServerConfig { explicit, globals }
}

/// `--context-size max` resolves against the model's GGUF context length,
/// which is only known after the model is fetched — hence the deferred
/// parse the handler performs.
#[test]
fn ctx_size_max_resolves_against_model_metadata() {
    let arg = parse_ctx_size_flag(Some("max")).unwrap();
    assert_eq!(arg, Some(CtxSizeArg::Max));

    let cfg = unified(
        ServerConfigOptions {
            context_size: arg.and_then(|a| a.resolve(Some(131_072))),
            ..Default::default()
        },
        GlobalDefaults::default(),
    );

    assert_eq!(resolve_context_size(&cfg.resolved_options()), 131_072);
}

/// An omitted `--context-size` must fall through the cascade rather than
/// pinning the context to a hardcoded value.
#[test]
fn omitted_ctx_size_falls_through_to_the_global_default() {
    let cfg = unified(
        ServerConfigOptions::default(),
        GlobalDefaults {
            default_ctx: Some(8192),
            ..Default::default()
        },
    );

    assert_eq!(resolve_context_size(&cfg.resolved_options()), 8192);
}

/// An absent `--mlock` must stay `None`, not `Some(false)`: the flag's
/// absence is "no opinion", which lets lower tiers still apply.
#[test]
fn absent_mlock_flag_expresses_no_opinion() {
    let cfg = unified(
        ServerConfigOptions {
            mlock: false.then_some(true),
            ..Default::default()
        },
        GlobalDefaults::default(),
    );

    assert_eq!(cfg.resolved_options().mlock, None);
}

#[test]
fn mlock_flag_reaches_the_resolved_options() {
    let cfg = unified(
        ServerConfigOptions {
            mlock: true.then_some(true),
            ..Default::default()
        },
        GlobalDefaults::default(),
    );

    assert_eq!(cfg.resolved_options().mlock, Some(true));
}

/// `--port` is the proxy's listener and `--llama-port` the upstream. They
/// must stay distinct or the proxy would try to bind the port its own
/// llama-server is on.
#[test]
fn proxy_and_llama_ports_are_carried_separately() {
    let cfg = unified(
        ServerConfigOptions::default(),
        GlobalDefaults {
            proxy_port: 8123,
            llama_base_port: 5500,
            ..Default::default()
        },
    );

    assert_eq!(cfg.to_proxy_config().port, 8123);
    assert_eq!(cfg.globals.llama_base_port, 5500);
}

/// Serve binds loopback by default — the security gap that motivated
/// routing this command through the proxy stack in the first place.
#[test]
fn serve_binds_loopback_by_default() {
    let cfg = unified(ServerConfigOptions::default(), GlobalDefaults::default());
    assert_eq!(cfg.to_proxy_config().host, "127.0.0.1");
}

/// `--host` must reach the proxy config — otherwise there is no way to
/// serve a pinned endpoint to another machine on a trusted network.
#[test]
fn explicit_host_overrides_the_loopback_default() {
    let cfg = unified(
        ServerConfigOptions::default(),
        GlobalDefaults {
            host: "0.0.0.0".to_string(),
            ..Default::default()
        },
    );
    assert_eq!(cfg.to_proxy_config().host, "0.0.0.0");
}

// ---------------------------------------------------------------
// Cache flags (#633 — parity with `gglib proxy`)
// ---------------------------------------------------------------

/// Without `--cache`, no `--slot-save-path` may reach llama-server even
/// when a directory was named: the master switch outranks the directory,
/// so "cache off" means byte-for-byte no cache flags.
#[test]
fn slot_dir_without_cache_flag_emits_no_slot_path() {
    let cfg = unified(
        ServerConfigOptions::default(),
        GlobalDefaults {
            cache_enabled: false,
            slot_dir: Some(PathBuf::from("/custom/slots")),
            ..Default::default()
        },
    );

    assert_eq!(cfg.resolved_options().slot_save_path, None);
    assert_eq!(cfg.to_proxy_config().slot_dir, None);
}

/// `--cache --slot-dir` must reach the pinned model's launch options —
/// the path by which disk KV-slot persistence works on `serve` at all.
#[test]
fn cache_flag_carries_the_slot_dir_into_launch_options() {
    let cfg = unified(
        ServerConfigOptions::default(),
        GlobalDefaults {
            cache_enabled: true,
            slot_dir: Some(PathBuf::from("/custom/slots")),
            ..Default::default()
        },
    );

    assert_eq!(
        cfg.resolved_options().slot_save_path,
        Some(PathBuf::from("/custom/slots"))
    );
}

/// `--cache` with no directory falls back to the default rather than
/// silently disabling persistence.
#[test]
fn cache_flag_without_slot_dir_uses_the_default_directory() {
    gglib_core::paths::isolate_data_root();
    let cfg = unified(
        ServerConfigOptions::default(),
        GlobalDefaults {
            cache_enabled: true,
            ..Default::default()
        },
    );

    assert!(cfg.resolved_options().slot_save_path.is_some());
}

// ---------------------------------------------------------------
// The port
// ---------------------------------------------------------------

/// The body `gglib serve` sends for `argv`, over a plan made the way
/// `serve_here` makes it: the port flag where there is one, the built-in
/// default where there is not.
fn body_for(argv: &[&str]) -> StartProxyBody {
    let Some(Commands::Serve { options, cache, .. }) = Cli::parse_from(argv).command else {
        panic!("{argv:?} is not `gglib serve`");
    };
    let mut globals = GlobalDefaults::default();
    if let Some(port) = options.port {
        globals.proxy_port = port;
    }
    let planned = unified(ServerConfigOptions::default(), globals).to_proxy_config();
    start_body(
        planned,
        PinnedSpec::default(),
        options.host,
        options.port,
        &cache,
        None,
    )
}

/// Without `--port` the plan still carries a port, the built-in default, and
/// the daemon must not be sent it: sent, it is a port somebody chose as far
/// as the daemon can tell, and the stored `proxy_port` is never consulted.
/// The port reported is the one the daemon answers.
#[tokio::test]
async fn without_a_port_flag_the_plans_default_port_is_not_sent() {
    let body = body_for(&["gglib", "serve", "qwen3"]);

    let started = started(&body, Some(9000), &Settings::default()).await;

    assert!(started.sent_no_port(), "{}", started.sent);
    assert_eq!(started.port, 9000);
}

#[tokio::test]
async fn a_port_flag_is_sent_as_typed() {
    let body = body_for(&["gglib", "serve", "qwen3", "--port", "8123"]);

    let started = started(&body, Some(8123), &Settings::default()).await;

    assert_eq!(started.sent["port"], 8123);
    assert_eq!(started.port, 8123);
}

/// `serve` sends the daemon the `--host` and `--cache` flags as typed, never
/// the plan's resolved loopback and no-cache: absent, the stored settings
/// decide, as they do for the port.
#[test]
fn serve_sends_the_host_and_cache_flags_as_typed() {
    use crate::shared_args::CacheArgs;
    let planned =
        unified(ServerConfigOptions::default(), GlobalDefaults::default()).to_proxy_config();
    let no_cache = CacheArgs {
        cache: false,
        slot_dir: None,
        cache_disk_gb: None,
    };
    let bare = super::start_body(
        planned.clone(),
        gglib_core::ports::PinnedSpec::default(),
        None,
        None,
        &no_cache,
        None,
    );
    assert_eq!(
        bare.host, None,
        "the plan's loopback is not sent as a choice"
    );
    assert_eq!(bare.cache, None, "no `--cache` is not an explicit off");

    let cache = CacheArgs {
        cache: true,
        slot_dir: None,
        cache_disk_gb: Some(4),
    };
    let named = super::start_body(
        planned,
        gglib_core::ports::PinnedSpec::default(),
        Some("0.0.0.0".to_owned()),
        Some(8123),
        &cache,
        None,
    );
    assert_eq!(named.host.as_deref(), Some("0.0.0.0"));
    assert_eq!(named.cache, Some(true));
    assert_eq!(named.cache_disk_gb, Some(4));
}

/// `--jinja` takes `auto`, `on` or `off`, as `model update --jinja` does:
/// `on` asks for `--jinja` as the bare switch did, `off` for `--no-jinja`,
/// and `auto` leaves the launch to the model's own default and its tags, as
/// leaving the flag out does. A bare `--jinja` is refused.
#[test]
fn jinja_takes_auto_on_or_off() {
    let jinja = |args: &[&str]| {
        let argv = [&["gglib", "serve", "qwen3"], args].concat();
        let Some(Commands::Serve { options, .. }) = Cli::parse_from(argv).command else {
            panic!("{args:?} is not `gglib serve`");
        };
        super::launch_jinja(&options)
    };

    assert_eq!(jinja(&["--jinja", "on"]), Some(true));
    assert_eq!(jinja(&["--jinja", "off"]), Some(false));
    assert_eq!(jinja(&["--jinja", "auto"]), None);
    assert_eq!(jinja(&[]), None);
    assert!(Cli::try_parse_from(["gglib", "serve", "qwen3", "--jinja"]).is_err());
}

// ---------------------------------------------------------------
// An effort level the template does not list
// ---------------------------------------------------------------

/// A model whose template's list is `levels`, or unknown for `None`.
fn listing(levels: Option<&[&str]>) -> gglib_core::Model {
    let new = gglib_core::NewModel::new(
        "qwen3".to_owned(),
        "/m/qwen3.gguf".into(),
        Some(8.0),
        chrono::Utc::now(),
    );
    let mut model = gglib_core::Model::stored(3, &new);
    model.template_caps = levels.map(|levels| gglib_core::domain::TemplateCaps {
        supports_reasoning_effort: Some(true),
        reasoning_effort_levels: Some(levels.iter().map(|&l| l.to_owned()).collect()),
        ..gglib_core::domain::TemplateCaps::default()
    });
    model
}

/// The level `gglib serve qwen3 <flags>` sends, as `serve_here` states its
/// sampling, and the banner line it earns on `model`.
fn effort_line(flags: &[&str], model: &gglib_core::Model) -> (Option<String>, Option<String>) {
    let argv = [&["gglib", "serve", "qwen3"], flags].concat();
    let Some(Commands::Serve { sampling, .. }) = Cli::parse_from(argv).command else {
        panic!("{flags:?} is not `gglib serve`");
    };
    let stated = sampling.into_override().expect("a sampling flag");
    let sent = stated.reasoning_effort.map(|l| l.as_str().to_owned());
    (sent, super::unlisted_effort_line(&stated, model))
}

/// `--reasoning-effort max` on Qwen3.8's list earns a note naming the listed
/// levels, and the stated sampling still carries `max`.
#[test]
fn a_level_the_template_does_not_list_is_noted_and_still_sent() {
    let qwen = listing(Some(&["low", "medium", "xhigh"]));

    let (sent, line) = effort_line(&["--reasoning-effort", "max"], &qwen);

    assert_eq!(sent.as_deref(), Some("max"));
    assert_eq!(
        line.as_deref(),
        Some(
            "  Note: this model's template lists the reasoning-effort levels low, medium, \
             xhigh, and not max. The level is sent all the same: one the list leaves out \
             can still work."
        )
    );
}

/// `--reasoning-effort max` on Qwen3.8 at `b12774`, whose template rejects
/// `minimal` and `max`: the note says the level is rejected, and it is still
/// sent.
#[test]
fn a_level_the_template_rejects_is_noted_as_rejected_and_still_sent() {
    let mut qwen = listing(Some(&["low", "medium", "xhigh"]));
    if let Some(caps) = qwen.template_caps.as_mut() {
        caps.reasoning_effort_rejected = Some(vec!["minimal".into(), "max".into()]);
    }

    let (sent, line) = effort_line(&["--reasoning-effort", "max"], &qwen);

    assert_eq!(sent.as_deref(), Some("max"));
    assert_eq!(
        line.as_deref(),
        Some(
            "  Note: this model's template rejects the reasoning-effort level max. \
             llama-server answers a request that carries it with an error (HTTP 400). \
             The level is sent all the same."
        )
    );
}

/// A listed level, any level while the list is unknown, and sampling that
/// states no level earn no note.
#[test]
fn a_listed_unknown_or_unstated_level_earns_no_note() {
    let qwen = listing(Some(&["low", "medium", "xhigh"]));
    let unknown = listing(None);

    assert_eq!(effort_line(&["--reasoning-effort", "xhigh"], &qwen).1, None);
    assert_eq!(
        effort_line(&["--reasoning-effort", "max"], &unknown).1,
        None
    );
    assert_eq!(effort_line(&["--temperature", "0.5"], &qwen).1, None);
}
