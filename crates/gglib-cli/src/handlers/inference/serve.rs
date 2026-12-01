//! Serve command handler.
//!
//! `gglib serve <model>` starts the daemon's proxy pinned to a single model.
//! It is not a separate way to launch llama-server — the flags are resolved
//! locally through the full `UnifiedServerConfig` cascade, and the result
//! travels to the daemon as the `pinned` field of `POST /api/proxy/start`.
//!
//! Pinning exists for clients that cannot switch models via `/v1/models` —
//! VS Code Copilot's BYOK endpoint being the motivating case. Requests naming
//! any other model are refused rather than silently swapped.
//!
//! An image model takes its own path, `serve_image`: stable-diffusion.cpp
//! rather than llama.cpp, none of a chat model's flags, and one load.

use anyhow::Result;

use crate::bootstrap::CliContext;
use crate::daemon_client::StartProxyBody;
use crate::handlers::model::resolver;
use crate::presentation::style;
use crate::shared_args::{AccessArgs, CacheArgs, ContextArgs, MtpArgs, SamplingArgs, ServeOptions};
use crate::target::Target;

#[path = "serve_far.rs"]
mod serve_far;
#[path = "serve_image.rs"]
mod serve_image;
use gglib_app_services::launch_options::{ProxyGlobals, plan_pinned_launch};
use gglib_app_services::types::StartServerRequest;
use gglib_core::domain::ModelAction;
use gglib_core::ports::PinnedSpec;
use gglib_core::server_config::parse_ctx_size_flag;
use gglib_runtime::proxy::ProxyConfig;
use serve_far::serve_far;

use super::shared::{log_inference_info, log_mlock_info};

/// `--jinja` as the launch request carries it: `on` is `Some(true)`, `off`
/// `Some(false)`, and `auto` or no flag `None`, which leaves it to the
/// model's own default and its tags.
fn launch_jinja(options: &ServeOptions) -> Option<bool> {
    options
        .jinja
        .as_deref()
        .map(crate::handlers::model::update::TriState::parse)
        .and_then(crate::handlers::model::update::TriState::stored)
}

/// The banner line for a `--reasoning-effort` level in `stated`, the
/// sampling flags as typed, that `model`'s template rejects or does not list,
/// or `None` when no level was stated, the list holds it, or the lists are
/// unknown. The level is sent as given.
fn unlisted_effort_line(
    stated: &gglib_core::domain::InferenceConfig,
    model: &gglib_core::Model,
) -> Option<String> {
    let listed = gglib_core::domain::reasoning_effort_levels(&model.template_caps);
    let rejected = gglib_core::domain::reasoning_effort_rejected(&model.template_caps);
    let note = crate::reasoning_args::unlisted_effort_note(
        stated.reasoning_effort?,
        listed.as_deref(),
        rejected.as_deref(),
        "is sent",
    )?;
    Some(format!("  {note}"))
}

/// Execute the serve command: here, or on the paired machine.
///
/// On the paired machine "serve" is what the word can mean there: have the
/// model resident now, so the first turn does not wait. Only the name and
/// `--context-size` travel; every other flag configures a proxy on *this*
/// machine, and there is no proxy of this machine's on that one to
/// configure, so the parse refuses each one typed beside `--remote`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute(
    ctx: &CliContext,
    target: Target,
    identifier: String,
    context: ContextArgs,
    options: ServeOptions,
    sampling: SamplingArgs,
    profile_flag: Option<String>,
    mtp: MtpArgs,
    cache: CacheArgs,
    access: AccessArgs,
    verbose: bool,
) -> Result<()> {
    let far_identifier = identifier.clone();
    let far_ctx_size = context.ctx_size.clone();
    target
        .run(
            async move || {
                serve_here(
                    ctx,
                    identifier,
                    context,
                    options,
                    sampling,
                    profile_flag,
                    mtp,
                    cache,
                    access,
                    verbose,
                )
                .await
            },
            async move || serve_far(target, &far_identifier, far_ctx_size.as_deref()).await,
        )
        .await
}

/// Resolve the model's launch options locally (the full cascade), ask the
/// daemon to start the proxy pinned to it, and attach the dashboard.
#[allow(clippy::too_many_arguments)]
async fn serve_here(
    ctx: &CliContext,
    identifier: String,
    context: ContextArgs,
    options: ServeOptions,
    sampling: SamplingArgs,
    profile_flag: Option<String>,
    mtp: MtpArgs,
    cache: CacheArgs,
    access: AccessArgs,
    verbose: bool,
) -> Result<()> {
    let settings = ctx.app.settings().get().await?;

    // Resolve `--profile` or a `{model}:{profile}` suffix before model lookup:
    // the suffix names a profile, not a model, and must not reach the catalog.
    let selection = super::profile_selection::select(
        ctx.catalog.as_ref(),
        settings.inference_profiles.as_deref().unwrap_or_default(),
        &identifier,
        profile_flag.as_deref(),
    )
    .await?;

    // Absence and failure read differently: a missing model is the user's
    // typo, or the paired machine's id typed without --remote; a repository
    // error is neither. Which runtime to ensure is the model's to say, so it
    // is looked up first, and a miss is reported only after llama.cpp's
    // offer, as before there was a second runtime to choose.
    let found = resolver::resolve_for(ctx, &selection.model, ModelAction::Load).await;
    if let Ok(model) = &found
        && model.generates_images()
    {
        let flags = serve_image::ChatFlags {
            context: &context,
            options: &options,
            sampling: &sampling,
            mtp: &mtp,
            profile: selection.profile.is_some(),
        };
        return serve_image::serve_image(ctx, model, &flags, &cache, access).await;
    }

    // Ensure llama.cpp is installed before the daemon needs it.
    crate::handlers::config::engine::ensure_installed(
        gglib_core::domain::RuntimeKind::Llama,
        false,
    )
    .await?;
    let model = found?;

    // The raw `--context-size` flag is shape-validated at parse time, before the
    // model is known; resolving it here against the model's GGUF context
    // length is what makes `--context-size max` work.
    let ctx_arg = parse_ctx_size_flag(context.ctx_size.as_deref())?;

    // The cascade itself is shared with the GUI's pinned start
    // (`gglib_app_services::launch_options`), so the two surfaces cannot
    // drift; this handler only maps flags into the shared request shape and
    // prints the banners from the resolved plan.
    let plan = plan_pinned_launch(
        &model,
        &settings,
        &StartServerRequest {
            context_length: ctx_arg.and_then(|arg| arg.resolve(model.context_length)),
            port: None,
            jinja: launch_jinja(&options),
            reasoning_format: None,
            mtp_draft_n_max: mtp.mtp_draft_n_max,
            mtp_draft_p_min: mtp.mtp_draft_p_min,
            inference_params: Some(sampling.clone().into_inference_config()),
            mlock: context.mlock,
        },
        ProxyGlobals {
            host: options.host.clone(),
            default_ctx: None,
            proxy_port: options.port,
            // The daemon owns llama-server port allocation; a per-run value
            // has nothing to attach to. `config set llama-base-port`.
            llama_base_port: None,
            cache_enabled: cache.cache,
            slot_dir: cache.slot_dir.clone(),
            api_key: access.api_key.clone(),
            allowed_hosts: access.allowed_hosts.clone(),
            // The live path. gglib emits no sampler flags to llama-server
            // (ADR 0003/0004), so a value that does not travel as a
            // proxy-wide override does not reach the model at all.
            inference_override: sampling.clone().into_override(),
        },
    );
    // Only what was passed, not the full resolution. The resolution printed
    // here is the five-rung stored ladder; what a request actually gets is the
    // proxy's six-rung one, which additionally has the client's own rung
    // above it. Printing the former as if it were the latter states values no
    // request is guaranteed to see.
    let stated_sampling = sampling.into_override();
    let mtp_args = plan.mtp.clone();
    let effective_ctx = plan.effective_ctx;

    style::print_info_banner("Info", "\u{2139}\u{fe0f}");
    eprintln!("  Using model: {} (ID: {})", model.name, model.id);
    eprintln!("  File: {}", model.file_path.display());
    eprintln!("  Context size: {effective_ctx} (resolved)");
    log_mlock_info(context.mlock);
    if let Some(ref stated) = stated_sampling {
        log_inference_info(stated);
        warn_client_budgets_are_capped(stated);
        if let Some(line) = unlisted_effort_line(stated, &model) {
            eprintln!("{line}");
        }
    }
    match launch_jinja(&options) {
        Some(true) => eprintln!("  Jinja templates: enabled"),
        Some(false) => eprintln!("  Jinja templates: disabled"),
        None => {}
    }
    if mtp_args.enabled {
        eprintln!(
            "  MTP speculative decoding: enabled (n-max={}, p-min={:.2}, source={:?})",
            mtp_args.draft_n_max, mtp_args.draft_p_min, mtp_args.source
        );
    }
    style::print_banner_close();

    if verbose {
        tracing::debug!(
            model = %model.name,
            proxy_port = ?options.port,
            "starting pinned proxy on the daemon"
        );
    }

    let body = start_body(
        plan.unified.to_proxy_config(),
        plan.pinned,
        options.host.clone(),
        options.port,
        &cache,
        // The profile is carried by name: the proxy re-reads its list per
        // request, so an edit takes effect without restarting this endpoint.
        selection.profile.as_ref().map(|p| p.name.clone()),
    );

    let reach = super::proxy::reached(options.host.as_deref(), &settings);
    let attach = super::proxy::Attach::new(reach, access.api_key, true);
    super::proxy::start_and_attach(ctx, &body, &settings, options.yes, attach).await
}

/// What `gglib serve` asks the daemon to start: the proxy as `planned`,
/// pinned to `pinned`. `host`, `port` and `cache` are the flags as typed,
/// never `planned`'s: the plan resolves an absent flag to the built-in
/// default, which the daemon would read as a choice, while no value leaves
/// it to the stored `proxy_host`, `proxy_port` and `proxy_cache_on_disk`.
fn start_body(
    planned: ProxyConfig,
    pinned: PinnedSpec,
    host: Option<String>,
    port: Option<u16>,
    cache: &CacheArgs,
    default_profile: Option<String>,
) -> StartProxyBody {
    StartProxyBody {
        host,
        port,
        default_context: planned.default_context,
        cache: cache.cache.then_some(true),
        // `slot_dir` comes from the cascade rather than the raw flag: it has
        // already had the `cache_enabled` master switch applied and the
        // default directory filled in.
        slot_dir: planned.slot_dir,
        pinned: Some(pinned),
        cache_disk_gb: cache.cache_disk_gb,
        // Sampling rides the proxy-wide override. The pinned model's launch
        // options carry none: gglib passes llama-server no sampler flag
        // (ADR 0003/0004).
        inference_override: planned.inference_override,
        default_profile,
        api_key: planned.api_key,
        allowed_hosts: planned.allowed_hosts,
        replace: false,
    }
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod serve_tests;

/// Say so when a `serve` flag will override a client's own token budget.
///
/// `max_tokens` and `reasoning_budget_tokens` are the two values gglib lets an
/// untrusted client keep — the trust gate drops everything else it sends but
/// deliberately honours its budgets, because a budget states what the *client*
/// can afford rather than how the model should sample. An operator flag rides
/// the rung above, so naming either one here silently caps every client on
/// this endpoint, including the BYOK clients `serve` exists for.
///
/// Not a refusal: it is the operator's server and `cli_override` is exactly
/// the rung that says so. But it is a consequence worth stating to the person
/// who chose it, and unlike the coupling rule this needs no resolution
/// preview — it reads only which flags were typed, so it cannot be wrong.
fn warn_client_budgets_are_capped(stated: &gglib_core::domain::InferenceConfig) {
    let capped: Vec<&str> = [
        stated.max_tokens.map(|_| "--max-tokens"),
        stated
            .reasoning_budget_tokens
            .map(|_| "--reasoning-budget-tokens"),
    ]
    .into_iter()
    .flatten()
    .collect();

    if !capped.is_empty() {
        eprintln!(
            "  Note: {} overrides each client's own budget on this endpoint.",
            capped.join(" and ")
        );
    }
}
