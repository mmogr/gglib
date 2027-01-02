//! CLI handler for `gglib benchmark`.
//!
//! Mutating subcommands (compare, perf, tune) run on the gglib daemon — the
//! one process that owns llama-server — via its `/api/benchmark/…` SSE
//! routes; this handler streams the events back and renders them. Read-only
//! subcommands (list, show, model) stay local: they are DB reads.

use anyhow::{Context as _, Result, anyhow};

use gglib_core::domain::InferenceConfig;
use gglib_core::domain::benchmark::tune::config::{ScoreWeights, SweepSpec, TuneConfig};
use gglib_core::domain::benchmark::tune::task::{TaskSuite, TuneTask};
use gglib_core::domain::benchmark::{
    AgenticEvalConfig, AgenticEvalReport, ArmDelta, ArmScores, BenchmarkEvent,
    BenchmarkModelResult, CompareConfig, DeltaWithheld, ModelCompareResult, ModelPerfResult,
    PerfConfig,
};
use gglib_core::format_duration_human;

use crate::benchmark_commands::BenchmarkCommand;
use crate::bootstrap::CliContext;
use crate::daemon_client;
use crate::handlers::model::resolver;
use crate::presentation::style;
use crate::presentation::table_layout::{Column, Shorten, Table};
use crate::presentation::terminal::stdout_width;

#[path = "benchmark_verdicts.rs"]
mod benchmark_verdicts;
use benchmark_verdicts::{render_control_block, render_noise_block, render_paired_block};

// ─── Public entry point ──────────────────────────────────────────────────────

/// Route a `BenchmarkCommand` to its handler.
pub(crate) async fn dispatch(ctx: &CliContext, cmd: BenchmarkCommand) -> Result<()> {
    match cmd {
        BenchmarkCommand::Compare {
            prompt,
            models,
            system_prompt,
            temperature,
            max_tokens,
            ctx_size,
        } => {
            cmd_compare(
                ctx,
                prompt,
                models,
                system_prompt,
                temperature,
                max_tokens,
                ctx_size,
            )
            .await
        }

        BenchmarkCommand::Perf {
            models,
            pp,
            tg,
            reps,
        } => cmd_perf(ctx, models, pp, tg, reps).await,

        BenchmarkCommand::Tune {
            model,
            sweep,
            task_suite,
            seed_from_family_presets,
            prune_fraction,
            weight_tool_accuracy,
            weight_loop_avoidance,
            weight_task_completion,
            ctx_size,
            apply,
        } => {
            cmd_tune(
                ctx,
                model,
                sweep,
                task_suite,
                seed_from_family_presets,
                prune_fraction,
                weight_tool_accuracy,
                weight_loop_avoidance,
                weight_task_completion,
                ctx_size,
                apply,
            )
            .await
        }

        BenchmarkCommand::Agentic {
            model,
            task_suite,
            ctx_size,
            seeds,
            no_control,
            no_replicate,
            replicate_pairs,
            control_seeds,
            proxy,
            json,
            output,
        } => {
            cmd_agentic(
                ctx,
                model,
                task_suite,
                ctx_size,
                seeds,
                !no_control,
                !no_replicate,
                replicate_pairs,
                control_seeds,
                proxy,
                json,
                output,
            )
            .await
        }

        // Read-only commands: plain DB reads, no daemon involved.
        BenchmarkCommand::List { limit } => cmd_list(ctx, limit).await,
        BenchmarkCommand::Show { run_id } => cmd_show(ctx, run_id).await,
        BenchmarkCommand::Model { model_id } => cmd_model(ctx, model_id).await,
    }
}

/// Run one benchmark on the daemon, rendering its SSE events as they land.
///
/// Dropping the stream (Ctrl-C aborts the future) disconnects the request,
/// which is the daemon's cancellation signal — the run stops at the next
/// model boundary and VRAM is freed.
#[expect(
    clippy::future_not_send,
    reason = "generic over the caller's body and callback; each command awaits it in place, \
              none spawns it"
)]
async fn run_on_daemon(
    path: &str,
    body: &impl serde::Serialize,
    mut on_event: impl FnMut(&BenchmarkEvent),
) -> Result<()> {
    let handle = daemon_client::ensure_daemon().await?;
    let url = format!("{}{path}", daemon_client::base_url());
    let stream = daemon_client::sse::stream_json::<BenchmarkEvent, _>(
        &handle.client,
        &url,
        handle.api_key.as_deref(),
        body,
        |event| on_event(&event),
    );
    tokio::select! {
        result = stream => result,
        _ = tokio::signal::ctrl_c() => {
            eprintln!("\n  cancelled — the daemon stops the run at the next model boundary");
            Ok(())
        }
    }
}

// ─── Resolve model identifier → i64 ──────────────────────────────────────────

async fn resolve_model_ids(ctx: &CliContext, identifiers: &[String]) -> Result<Vec<i64>> {
    let mut ids = Vec::with_capacity(identifiers.len());
    for name in identifiers {
        ids.push(resolver::resolve_model_identifier(ctx, name).await?.id);
    }
    Ok(ids)
}

// ─── benchmark compare ────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
async fn cmd_compare(
    ctx: &CliContext,
    prompt: String,
    models: Vec<String>,
    system_prompt: Option<String>,
    temperature: Option<f32>,
    max_tokens: Option<u32>,
    ctx_size: Option<u64>,
) -> Result<()> {
    let model_ids = resolve_model_ids(ctx, &models).await?;

    let inference = if temperature.is_some() || max_tokens.is_some() {
        Some(InferenceConfig {
            temperature,
            max_tokens,
            ..Default::default()
        })
    } else {
        None
    };
    let config = CompareConfig {
        model_ids,
        prompt,
        system_prompt,
        inference,
        ctx_size,
    };

    style::print_info_banner("Benchmark Compare", "\u{1f4ca}");
    eprintln!("  Models : {}", models.join(", "));
    style::print_banner_close();

    run_on_daemon(
        daemon_client::paths::BENCHMARK_COMPARE_PATH,
        &config,
        render_event,
    )
    .await
}

// ─── benchmark perf ───────────────────────────────────────────────────────────

async fn cmd_perf(
    ctx: &CliContext,
    models: Vec<String>,
    pp: u32,
    tg: u32,
    reps: u32,
) -> Result<()> {
    let model_ids = resolve_model_ids(ctx, &models).await?;

    let config = PerfConfig {
        model_ids,
        pp_tokens: pp,
        tg_tokens: tg,
        repetitions: reps,
    };

    style::print_info_banner("Benchmark Perf", "\u{26a1}");
    eprintln!(
        "  Models : {}  |  pp={pp}  tg={tg}  reps={reps}",
        models.join(", ")
    );
    style::print_banner_close();

    run_on_daemon(
        daemon_client::paths::BENCHMARK_PERF_PATH,
        &config,
        render_event,
    )
    .await
}

// ─── benchmark tune ───────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
async fn cmd_tune(
    ctx: &CliContext,
    model: String,
    sweep: Vec<String>,
    task_suite: String,
    seed_from_family_presets: bool,
    prune_fraction: f32,
    weight_tool_accuracy: Option<f32>,
    weight_loop_avoidance: Option<f32>,
    weight_task_completion: Option<f32>,
    ctx_size: Option<u64>,
    apply: bool,
) -> Result<()> {
    let model_id = resolver::resolve_model_identifier(ctx, &model).await?.id;

    let sweep_spec = parse_sweep_args(&sweep)?;
    let resolved_task_suite = load_task_suite(&task_suite)?;

    // Send weights only when the user actually named one. Spelling out the
    // defaults would pin a copy of them into the request, which is both a
    // second source of truth and a compatibility hazard: a daemon from an
    // older build rejects a weights object whose shape it does not know,
    // while an absent field it fills in itself. `TuneConfig::weights` carries
    // `skip_serializing_if`, so `None` here really is an absent key and not a
    // `null` — which that older daemon would reject just as hard.
    //
    // Naming a flag still sends the whole object, and so still trips such a
    // daemon. That is unavoidable: the request has to carry the value the
    // user asked for. What this avoids is tripping it by default.
    let weights = (weight_tool_accuracy.is_some()
        || weight_loop_avoidance.is_some()
        || weight_task_completion.is_some())
    .then(|| {
        let defaults = ScoreWeights::default();
        ScoreWeights {
            tool_accuracy: weight_tool_accuracy.unwrap_or(defaults.tool_accuracy),
            loop_avoidance: weight_loop_avoidance.unwrap_or(defaults.loop_avoidance),
            task_completion: weight_task_completion.unwrap_or(defaults.task_completion),
        }
    });

    let config = TuneConfig {
        model_id,
        task_suite: resolved_task_suite,
        sweep: sweep_spec,
        seed_from_family_presets,
        weights,
        prune_fraction,
        ctx_size,
        // A person at a terminal: the activity surfaces show this run as
        // the operator's, not the daemon's.
    };

    style::print_info_banner("Benchmark Tune", "\u{1f3af}");
    eprintln!("  Model : {model}");
    eprintln!("  Suite : {task_suite}");
    style::print_banner_close();

    let mut completed_run: Option<i64> = None;
    run_on_daemon(
        daemon_client::paths::BENCHMARK_TUNE_PATH,
        &config,
        |event| {
            if let BenchmarkEvent::RunComplete { run_id } = event {
                completed_run = Some(*run_id);
            }
            render_event(event);
        },
    )
    .await?;

    if apply {
        match completed_run {
            Some(run_id) => apply_gated(run_id).await?,
            None => eprintln!(
                "{}note:{} the run did not complete, so there is nothing to judge",
                style::WARNING,
                style::RESET
            ),
        }
    }

    Ok(())
}

/// Ask the daemon to judge the run against the apply gate and render the
/// verdict — a refusal is an outcome with evidence, not an error.
async fn apply_gated(run_id: i64) -> Result<()> {
    use gglib_app_services::benchmark::tune::apply_run::ApplyOutcome;
    use gglib_core::domain::benchmark::tune::apply::ApplyVerdict;

    let handle = daemon_client::ensure_daemon().await?;
    let outcome: ApplyOutcome = handle
        .tune_apply(run_id)
        .send()
        .await
        .context("apply request failed")?
        .error_for_status()
        .context("apply request rejected")?
        .json()
        .await
        .context("apply response unreadable")?;

    let applied = outcome.verdict.applies();
    let colour = if applied {
        style::SUCCESS
    } else {
        style::WARNING
    };
    println!("{colour}{}{RESET}", outcome.verdict, RESET = style::RESET);
    println!("  {}", outcome.verdict.rationale());
    if let ApplyVerdict::Apply {
        paired: Some(p), ..
    } = &outcome.verdict
    {
        println!(
            "  paired: {}W-{}L-{}T over {} tasks",
            p.wins, p.losses, p.ties, p.pairs
        );
    }
    Ok(())
}

/// Run the raw-vs-gglib A/B agentic eval on the daemon and render the delta.
#[allow(clippy::too_many_arguments)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each bool is one independent `benchmark agentic` flag, passed through from clap"
)]
async fn cmd_agentic(
    ctx: &CliContext,
    model: String,
    task_suite: String,
    ctx_size: Option<u64>,
    seeds: Option<Vec<Option<u32>>>,
    include_control: bool,
    replicate_raw: bool,
    replicate_pairs: usize,
    control_seeds: usize,
    include_proxy: bool,
    json: bool,
    output: Option<std::path::PathBuf>,
) -> Result<()> {
    let model_id = resolver::resolve_model_identifier(ctx, &model).await?.id;

    let seeds = crate::benchmark_commands::resolve_seeds(seeds);
    let config = AgenticEvalConfig {
        model_id,
        task_suite: load_task_suite(&task_suite)?,
        weights: None,
        ctx_size,
        seeds: seeds.clone(),
        include_control,
        replicate_raw,
        replicate_pairs,
        control_seeds,
        include_proxy,
    };

    let mut arms = vec!["raw (pipeline bypassed)", "gglib (full pipeline)"];
    if include_proxy {
        arms.push("raw opening with auto (the proxy's baseline)");
        arms.push("proxy (every turn through gglib-proxy)");
    }
    if replicate_raw {
        arms.push("raw again (A/A, disjoint seeds)");
    }
    if include_control {
        arms.push("control (sampling deliberately broken)");
    }
    style::print_info_banner("Agentic A/B Eval", "\u{2696}\u{fe0f}");
    eprintln!("  Model : {model}");
    eprintln!("  Suite : {task_suite}");
    eprintln!("  Arms  : {}", arms.join(" vs "));
    if seeds.is_empty() {
        eprintln!(
            "  Seeds : none — one unseeded run per task, so scores carry full decode variance"
        );
    } else {
        eprintln!(
            "  Seeds : {list} ({n} {runs} per task, scores are their mean)",
            list = seeds
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            n = seeds.len(),
            runs = plural(seeds.len(), "run"),
        );
    }
    // Stated up front rather than discovered in the report: the control's
    // composite sits beside two five-seed numbers and is not one of them.
    if include_control && !seeds.is_empty() && control_seeds < seeds.len() {
        eprintln!(
            "  Note  : the control repeats only {n} of them — it is the slowest arm by far and \
             only has to clear a detection threshold",
            n = control_seeds.max(1),
        );
    }
    style::print_banner_close();

    let mut report: Option<AgenticEvalReport> = None;
    run_on_daemon(
        daemon_client::paths::BENCHMARK_AGENTIC_PATH,
        &config,
        |event| {
            // The verdicts are not read off the wire: they are judged here,
            // by this build's rules, so `--json` and `--output` carry them.
            if let BenchmarkEvent::AgenticEvalComplete { report: r } = event {
                report = Some((**r).clone().with_verdicts());
            }
            render_event(event);
        },
    )
    .await?;

    let report = report.ok_or_else(|| {
        anyhow!("the eval ended without a report (run may have been aborted or failed)")
    })?;

    render_agentic_report(&report);

    if json || output.is_some() {
        // The version alone does not name a build: `main` carries the last
        // released version until the next release. The commit beside it does,
        // and is null from a build made where there was no git.
        let build = crate::handlers::config::copy_version::Build::running();
        let export = serde_json::json!({
            "gglib_version": build.version,
            "gglib_commit": build.commit,
            "hardware": fetch_hardware_snapshot().await,
            "report": report,
        });
        let pretty = serde_json::to_string_pretty(&export)?;
        if let Some(path) = output {
            std::fs::write(&path, &pretty)
                .with_context(|| format!("failed to write {}", path.display()))?;
            eprintln!("  report written to {}", path.display());
        }
        if json {
            println!("{pretty}");
        }
    }

    Ok(())
}

/// Render the A/B table: one row per axis, columns raw / gglib / delta.
fn render_agentic_report(report: &AgenticEvalReport) {
    eprintln!();
    eprintln!(
        "  {BOLD}{model} ({params}{quant}) @ {ctx} ctx{RESET}",
        model = report.model_name,
        params = crate::presentation::format_params(report.param_count_b),
        quant = report
            .quantization
            .as_deref()
            .map_or(String::new(), |q| format!(", {q}")),
        ctx = report.ctx_size,
        BOLD = style::BOLD,
        RESET = style::RESET,
    );
    // The sample size, stated before any score. A composite from one seed and
    // one from five are different measurements, and a table that renders them
    // identically invites exactly the over-reading this eval exists to stop.
    eprintln!();
    if report.gglib.seeds > 1 {
        eprintln!(
            "  {MUTED}every score below is the mean of {seeds} seeds ({runs} runs per arm):              {list}{RESET}",
            seeds = report.gglib.seeds,
            runs = report.gglib.runs,
            list = report
                .seeds
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            MUTED = style::MUTED,
            RESET = style::RESET,
        );
    } else {
        eprintln!(
            "  {WARN}single sample per task — these scores carry full decode variance. Two runs              of the identical raw arm have scored 0.728 and 0.543 on this suite.{RESET}",
            WARN = style::WARNING,
            RESET = style::RESET,
        );
    }
    eprintln!();
    eprintln!("  axis              raw    gglib   delta");
    render_axis_rows(&report.raw, &report.gglib, &report.delta);
    // An arm that never reached a second tool batch cannot have looped, so its
    // loop-avoidance score is unmeasured rather than perfect. Say so, and say
    // over how many tasks — the denominator is the whole story.
    if report.raw.loop_avoidance.is_none() || report.gglib.loop_avoidance.is_none() {
        eprintln!(
            "  {MUTED}loop avoidance measured on {raw}/{total} raw and {gglib}/{total} gglib \
             tasks; an axis only one arm measured is dropped from both composites in the \
             delta{RESET}",
            raw = report.raw.loop_eligible,
            gglib = report.gglib.loop_eligible,
            total = report.tasks.len(),
            MUTED = style::MUTED,
            RESET = style::RESET,
        );
    }

    render_withheld_block(report);
    render_unmeasured_block(report);
    render_noise_block(report);
    render_paired_block(report);
    render_control_block(report);
    render_proxy_block(report);
    render_stability_block(report);
    render_efficiency_block(report);
    render_generation_block(report);
    eprintln!();
}

/// The four axis rows under a header the caller prints: `first`, `second`,
/// and the delta between them, coloured by its sign.
fn render_axis_rows(first: &ArmScores, second: &ArmScores, delta: &ArmDelta) {
    eprintln!("  ─────────────── ────── ────── ───────");
    for (name, a, b, d) in [
        (
            "tool accuracy  ",
            Some(first.tool_accuracy),
            Some(second.tool_accuracy),
            delta.tool_accuracy,
        ),
        (
            "loop avoidance ",
            first.loop_avoidance,
            second.loop_avoidance,
            delta.loop_avoidance,
        ),
        (
            "task completion",
            Some(first.task_completion),
            Some(second.task_completion),
            delta.task_completion,
        ),
        (
            "composite      ",
            Some(first.composite),
            Some(second.composite),
            delta.composite,
        ),
    ] {
        let colour = match d {
            Some(d) if d > 0.0 => style::SUCCESS,
            Some(d) if d < 0.0 => style::DANGER,
            _ => "",
        };
        eprintln!(
            "  {name} {a} {b} {colour}{d}{RESET}",
            a = fmt_axis(a, 6),
            b = fmt_axis(b, 6),
            d = fmt_delta(d),
            RESET = style::RESET
        );
    }
}

/// The proxy pair: what going through the proxy changed on this model, and
/// whether its repair did anything at all.
///
/// Both arms open with `tool_choice: "auto"`, under which the proxy judges
/// every call, so they get a table of their own rather than two more columns
/// beside raw and gglib, which open with `"required"`. The delta is everything
/// the proxy does, its request pipeline included. The repair counts come last
/// and matter most: a repaired call reaches the agent as the repaired call, so
/// the scores alone cannot say whether repair ran.
fn render_proxy_block(report: &AgenticEvalReport) {
    let Some(pair) = &report.proxy else {
        return;
    };
    let (muted, warn, reset) = (style::MUTED, style::WARNING, style::RESET);
    eprintln!();
    eprintln!(
        "  {bold}through gglib-proxy{reset}  {muted}both arms open with tool_choice \"auto\", \
         under which the proxy judges every call whose schema it can judge; compare them \
         with each other, not with the \
         table above{reset}",
        bold = style::BOLD,
    );
    eprintln!("  axis              auto   proxy   delta");
    render_axis_rows(&pair.raw_auto, &pair.proxy, &pair.delta);
    // `delta_of` names its counts for raw and gglib; here they are raw (auto)
    // and the proxy arm.
    if let Some(DeltaWithheld::ContaminatedByUnmeasuredRuns { raw, gglib }) = pair.delta.withheld {
        eprintln!(
            "  {warn}delta withheld: {raw} raw (auto) and {gglib} proxy runs never reached the \
             model, so a difference here would be partly a difference in failures{reset}"
        );
    }
    eprintln!(
        "  {muted}the delta is everything the proxy does, its request pipeline included; the \
         counts below say whether repair was part of it{reset}"
    );
    if let Some(p) = &pair.paired {
        eprintln!(
            "  {muted}paired: the proxy scored higher on {w}, raw (auto) on {l}, {t} tied, of \
             {n} {pairs}{pv}{reset}",
            w = p.wins,
            l = p.losses,
            t = p.ties,
            n = p.pairs,
            pairs = plural(p.pairs, "pair"),
            pv = p
                .p_value
                .map_or(String::new(), |v| format!("; one-sided p {v:.3}")),
        );
    }
    let d = &pair.defects;
    eprintln!(
        "  the proxy handled {req} {requests}: {att} {repairs} attempted, {ok} succeeded; \
         {trips} loop-guard {interventions}",
        req = d.requests,
        requests = plural_u64(d.requests, "request"),
        att = d.repairs_attempted,
        repairs = plural_u64(d.repairs_attempted, "repair"),
        ok = d.repairs_succeeded,
        trips = d.loop_guard_trips,
        interventions = plural_u64(d.loop_guard_trips, "intervention"),
    );
    if !pair.settings.tool_call_repair {
        eprintln!(
            "  {warn}repair was off (GGLIB_DISABLE_TOOL_REPAIR is set), so this pair measured \
             the proxy without it{reset}"
        );
    } else if d.repairs_attempted == 0 {
        eprintln!(
            "  {muted}the proxy attempted no repair: no call it could judge broke its schema, so \
             this pair says nothing about what repair changes{reset}"
        );
    }
}

/// [`plural`] for a count held as `u64`, as the defect counters are.
fn plural_u64(count: u64, word: &str) -> String {
    plural(usize::try_from(count).unwrap_or(usize::MAX), word)
}

/// What each arm generated, as opposed to how much.
///
/// The efficiency table above says a run cost 950 seconds and 33,000 tokens. It
/// cannot say whether that was a model thinking or a model failing to stop, and
/// the two call for opposite responses — one is a question about the sampling
/// recipe, the other is a bug. Everything here was already streaming through the
/// eval and being discarded.
fn render_generation_block(report: &AgenticEvalReport) {
    let arms = [("raw", &report.raw), ("gglib", &report.gglib)];
    if arms.iter().all(|(_, a)| a.generated.llm_calls == 0) {
        // A report from before this was recorded. Say nothing rather than
        // printing a table of zeros that reads as "the model generated nothing".
        return;
    }

    eprintln!();
    eprintln!("  what was generated  raw    gglib");
    eprintln!("  ───────────────── ────── ────────");
    eprintln!(
        "  llm requests      {raw:>6} {gglib:>8}",
        raw = report.raw.generated.llm_calls,
        gglib = report.gglib.generated.llm_calls,
    );
    eprintln!(
        "  reasoning chars   {raw:>6} {gglib:>8}",
        raw = fmt_count(Some(report.raw.generated.reasoning_chars)),
        gglib = fmt_count(Some(report.gglib.generated.reasoning_chars)),
    );
    eprintln!(
        "  answer chars      {raw:>6} {gglib:>8}",
        raw = fmt_count(Some(report.raw.generated.answer_chars)),
        gglib = fmt_count(Some(report.gglib.generated.answer_chars)),
    );
    eprintln!(
        "  widest call batch {raw:>6} {gglib:>8}",
        raw = report.raw.generated.max_tool_calls_in_batch,
        gglib = report.gglib.generated.max_tool_calls_in_batch,
    );

    // Characters, not tokens, and the report says so rather than letting a
    // reader assume: the upstream reports one completion-token total and no
    // split, so a token-level reasoning share would be a number nobody measured.
    eprintln!(
        "  {MUTED}characters, not tokens — the upstream reports no reasoning/answer token \
         split.{RESET}",
        MUTED = style::MUTED,
        RESET = style::RESET,
    );
    // The ambiguity that would otherwise be read as a finding.
    if arms
        .iter()
        .any(|(_, a)| a.generated.reasoning_chars == 0 && a.generated.answer_chars > 0)
    {
        eprintln!(
            "  {MUTED}zero reasoning chars is ambiguous: a model whose thinking is not split \
             into `reasoning_content` has it counted as answer text instead.{RESET}",
            MUTED = style::MUTED,
            RESET = style::RESET,
        );
    }
    for (name, arm) in arms {
        if arm.generated.system_warnings > 0 {
            eprintln!(
                "  {WARN}{name}: {n} runaway warning(s) — one over-wide batch raises two \
                 (the collector's slot limit, then the parallel-tool limit), and the \
                 generation behind it is paid for before being discarded. The daemon log \
                 carries the batch size this count cannot.{RESET}",
                n = arm.generated.system_warnings,
                WARN = style::WARNING,
                RESET = style::RESET,
            );
        }
    }
}

/// Why the delta column is empty, when it is.
///
/// Printed directly under the axis table rather than further down with the
/// other caveats. The figure is withheld rather than annotated, because a
/// warning printed beside the number it warns about can be skipped while the
/// number is read.
fn render_withheld_block(report: &AgenticEvalReport) {
    let Some(DeltaWithheld::ContaminatedByUnmeasuredRuns { raw, gglib }) = report.delta.withheld
    else {
        return;
    };
    eprintln!(
        "  {DANGER}delta withheld: {raw} raw and {gglib} gglib run(s) never reached the model, so \
         every arm mean above is diluted by scores that measure nothing.{RESET}",
        DANGER = style::DANGER,
        RESET = style::RESET,
    );
    eprintln!(
        "  {DANGER}Read the paired result below instead — it drops the affected pairs rather \
         than averaging them in.{RESET}",
        DANGER = style::DANGER,
        RESET = style::RESET,
    );
}

/// Runs that never reached the model, and so scored zero for it.
///
/// An arm where *every* run failed aborts the eval and never reaches this
/// renderer. What lands here is the partial case, which is worse to read
/// silently: the arm has real observations, so its numbers look ordinary while
/// being dragged toward zero by runs that measured nothing.
fn render_unmeasured_block(report: &AgenticEvalReport) {
    let arms = [
        ("raw", Some(&report.raw)),
        ("gglib", Some(&report.gglib)),
        ("A/A", report.raw_replicate.as_ref()),
        ("control", report.control.as_ref()),
        ("raw (auto)", report.proxy.as_ref().map(|p| &p.raw_auto)),
        ("proxy", report.proxy.as_ref().map(|p| &p.proxy)),
    ];
    let present: Vec<(&str, &ArmScores)> = arms
        .into_iter()
        .filter_map(|(name, scores)| scores.map(|s| (name, s)))
        .collect();

    // Reported even when every run was eventually measured. An arm that lost
    // three requests to the transport and won them back on a retry is fully
    // scored and *not* clean, and the run after it deserves to know the
    // upstream was flaky before it trusts a delta this one produced.
    let retried: Vec<(&str, &ArmScores)> = present
        .iter()
        .copied()
        .filter(|(_, s)| s.transport_retries > 0)
        .collect();
    if !retried.is_empty() {
        eprintln!();
        eprintln!(
            "  {WARN}runs that failed in transport and were retried:{RESET}",
            WARN = style::WARNING,
            RESET = style::RESET,
        );
        for (name, scores) in &retried {
            eprintln!(
                "  {WARN}  {name}: {n} retried attempt(s) across {runs} runs{RESET}",
                n = scores.transport_retries,
                runs = scores.runs,
                WARN = style::WARNING,
                RESET = style::RESET,
            );
        }
        eprintln!(
            "  {WARN}These scores come from a later attempt than the suite nominally ran.{RESET}",
            WARN = style::WARNING,
            RESET = style::RESET,
        );
    }

    let affected: Vec<(&str, &ArmScores)> = present
        .into_iter()
        .filter(|(_, s)| s.is_partly_unmeasured())
        .collect();
    if affected.is_empty() {
        return;
    }

    eprintln!();
    eprintln!(
        "  {DANGER}some runs never reached the model and scored zero for it:{RESET}",
        DANGER = style::DANGER,
        RESET = style::RESET,
    );
    for (name, scores) in affected {
        eprintln!(
            "  {DANGER}  {name}: {n}/{runs} runs unmeasured{RESET}",
            n = scores.unmeasured_runs,
            runs = scores.runs,
            DANGER = style::DANGER,
            RESET = style::RESET,
        );
    }
    eprintln!(
        "  {DANGER}Every mean above is diluted by them. Read those arms as a floor, not a \
         measurement.{RESET}",
        DANGER = style::DANGER,
        RESET = style::RESET,
    );
}

/// Tasks that disagreed with themselves across seeds.
///
/// The direct read of where run-to-run variance lives. A suite-level delta
/// smaller than the number of unstable tasks would suggest is a delta to
/// distrust, and this is what makes that judgement possible from the output
/// rather than from a re-run.
fn render_stability_block(report: &AgenticEvalReport) {
    if report.gglib.seeds < 2 {
        return;
    }
    let unstable = report.unstable_tasks();
    if unstable.is_empty() {
        eprintln!(
            "  {MUTED}every task returned the same verdict on all {seeds} seeds in both              arms{RESET}",
            seeds = report.gglib.seeds,
            MUTED = style::MUTED,
            RESET = style::RESET,
        );
        return;
    }
    eprintln!();
    eprintln!(
        "  {WARN}{n} task(s) flipped between seeds — this is where the suite's variance          is:{RESET}",
        n = unstable.len(),
        WARN = style::WARNING,
        RESET = style::RESET,
    );
    for task in unstable {
        let (raw_passed, gglib_passed) = task.pass_counts();
        eprintln!(
            "  {MUTED}  {id}: raw {raw}/{n}, gglib {gglib}/{n} seeds passed{RESET}",
            id = task.task_id,
            raw = raw_passed,
            gglib = gglib_passed,
            n = report.gglib.seeds,
            MUTED = style::MUTED,
            RESET = style::RESET,
        );
    }
}

/// The second table: what the quality axes cannot see.
///
/// Kept separate from the axis table on purpose. These figures are reported
/// beside the composite and never folded into it — they are the arm's cost,
/// not its correctness, and blending them would make the composite
/// incomparable across machines. Deltas here are ratios (`raw ÷ gglib`,
/// "gglib is N× better") rather than differences, because lower is better on
/// every row and the gaps are multiplicative.
fn render_efficiency_block(report: &AgenticEvalReport) {
    eprintln!();
    eprintln!("  efficiency          raw    gglib    factor");
    eprintln!("  ─────────────── ─────── ──────── ─────────");

    // Every row below is over the runs that reached the model, and every factor
    // is per run. Mixing populations inside one table is what let it report an
    // arm as "0.2× wall time" — 84% of which was five stalled runs waiting out
    // a ten-minute deadline — on the line above a throughput figure that had
    // already excluded those same runs from both of its terms.
    let raw_runs = format!("{}/{}", report.raw.measured_runs(), report.raw.runs);
    let gglib_runs = format!("{}/{}", report.gglib.measured_runs(), report.gglib.runs);
    eprintln!(
        "  measured runs   {raw_runs:>7} {gglib_runs:>8} {blank:>9}",
        blank = "—",
    );
    eprintln!(
        "  wall / run      {raw} {gglib} {colour}{factor}{RESET}",
        raw = format_args!("{:>7}", format_duration_human(per_run_ms(&report.raw))),
        gglib = format_args!("{:>8}", format_duration_human(per_run_ms(&report.gglib))),
        colour = factor_colour(report.delta.wall_time_speedup),
        factor = fmt_factor(report.delta.wall_time_speedup),
        RESET = style::RESET,
    );
    eprintln!(
        "  completion tok  {raw:>7} {gglib:>8} {colour}{factor}{RESET}",
        raw = fmt_count(report.raw.total_completion_tokens),
        gglib = fmt_count(report.gglib.total_completion_tokens),
        colour = factor_colour(report.delta.completion_token_ratio),
        factor = fmt_factor(report.delta.completion_token_ratio),
        RESET = style::RESET,
    );
    // Median first, because it is the row that describes a run. The mean sits
    // under it rather than replacing it: a wide gap between the two is the
    // finding — it says a few runs behaved nothing like the rest — and printing
    // either one alone hides that in opposite directions.
    eprintln!(
        "  1st call (med)  {raw:>7} {gglib:>8} {blank:>9}",
        raw = fmt_ms(report.raw.median_time_to_first_tool_call_ms),
        gglib = fmt_ms(report.gglib.median_time_to_first_tool_call_ms),
        blank = "—",
    );
    eprintln!(
        "  1st call (mean) {raw:>7} {gglib:>8} {blank:>9}",
        raw = fmt_ms(report.raw.mean_time_to_first_tool_call_ms),
        gglib = fmt_ms(report.gglib.mean_time_to_first_tool_call_ms),
        blank = "—",
    );
    eprintln!(
        "  throughput t/s  {raw:>7} {gglib:>8} {blank:>9}",
        raw = fmt_tps(&report.raw),
        gglib = fmt_tps(&report.gglib),
        blank = "—",
    );
    eprintln!(
        "  {MUTED}rows above cover measured runs only; `throughput t/s` is tokens over total \
         task time, not a decode rate.{RESET}",
        MUTED = style::MUTED,
        RESET = style::RESET,
    );
    for (name, arm) in [("raw", &report.raw), ("gglib", &report.gglib)] {
        if let Some(factor) = first_call_skew(arm) {
            eprintln!(
                "  {WARN}{name}: mean time to first call is {factor:.0}× its median — a few runs \
                 took far longer than the rest, so read neither figure as typical.{RESET}",
                WARN = style::WARNING,
                RESET = style::RESET,
            );
        }
    }
    // The suite's own cost, kept off the comparison rows because a stalled run
    // contributes its whole timeout: this answers "how long did I wait", which
    // is a different question from "which arm is faster".
    eprintln!(
        "  {MUTED}suite wall clock: raw {raw}, gglib {gglib} (all runs, timeouts \
         included){RESET}",
        raw = format_duration_human(report.raw.total_wall_ms),
        gglib = format_duration_human(report.gglib.total_wall_ms),
        MUTED = style::MUTED,
        RESET = style::RESET,
    );
}

/// How many times the mean time-to-first-call exceeds the median, when that
/// gap is wide enough to mean something. `None` when the two agree.
///
/// A skew this large is not a distribution with a tail — it is two populations
/// printed as one number. Three is the threshold because a genuinely unimodal
/// sample does not reach it, and the run this exists for came in near seventy.
fn first_call_skew(arm: &ArmScores) -> Option<f64> {
    const REPORTABLE_SKEW: f64 = 3.0;
    let mean = arm.mean_time_to_first_tool_call_ms?;
    let median = arm.median_time_to_first_tool_call_ms?;
    if median <= 0.0 {
        return None;
    }
    let factor = mean / median;
    (factor >= REPORTABLE_SKEW).then_some(factor)
}

/// Mean wall time per measured run, `0` when the arm measured nothing.
fn per_run_ms(arm: &ArmScores) -> u64 {
    let runs = arm.measured_runs();
    if runs == 0 {
        return 0;
    }
    arm.measured_wall_ms / runs as u64
}

/// `"seed"` or `"seeds"`. A one-seed run is the common case for the control
/// arm, and "1 disjoint seeds" reads like a formatting fault in output whose
/// whole job is to be believed.
fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        word.to_owned()
    } else {
        format!("{word}s")
    }
}

/// Green when gglib came out ahead on a ratio row, red when it came out behind.
fn factor_colour(factor: Option<f64>) -> &'static str {
    match factor {
        Some(f) if f > 1.0 => style::SUCCESS,
        Some(f) if f < 1.0 => style::DANGER,
        _ => "",
    }
}

/// `230.0×`, or an em-dash when the ratio was not measurable.
fn fmt_factor(factor: Option<f64>) -> String {
    factor.map_or_else(
        || format!("{:>9}", "—"),
        |f| {
            let rendered = if f >= 100.0 {
                format!("{f:.0}×")
            } else {
                format!("{f:.1}×")
            };
            format!("{rendered:>9}")
        },
    )
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "display only: a measured duration in milliseconds, rounded to a whole one"
)]
fn fmt_ms(millis: Option<f64>) -> String {
    let time = millis.map(|m| format_duration_human(m.round() as u64));
    time.unwrap_or_else(|| "—".to_owned())
}

fn fmt_count<T: std::fmt::Display>(count: Option<T>) -> String {
    count.map_or_else(|| "—".to_owned(), |c| c.to_string())
}

fn fmt_tps(scores: &ArmScores) -> String {
    scores
        .tg_tps
        .map_or_else(|| "—".to_owned(), |t| format!("{t:.1}"))
}

/// Render one axis cell, right-aligned in `width`, with an em-dash for an axis
/// that was never measured.
fn fmt_axis(value: Option<f64>, width: usize) -> String {
    value.map_or_else(
        || format!("{:>width$}", "—", width = width),
        |v| format!("{v:>width$.3}"),
    )
}

/// Render a delta cell, signed and right-aligned, with an em-dash when either
/// arm left the axis unmeasured.
fn fmt_delta(value: Option<f64>) -> String {
    value.map_or_else(|| format!("{:>7}", "—"), |v| format!("{v:>+7.3}"))
}

/// Best-effort hardware snapshot for the JSON export, from the daemon's
/// setup-status endpoint. `null` when unavailable — the report is still
/// valid, just unpinned to a machine.
async fn fetch_hardware_snapshot() -> serde_json::Value {
    daemon_client::DaemonHandle::new(gglib_proxy::loopback::client())
        .setup_status()
        .await
        .unwrap_or(serde_json::Value::Null)
}

/// Parse `--sweep DIM=V1,V2,...` arguments into a [`SweepSpec`].
fn parse_sweep_args(args: &[String]) -> Result<SweepSpec> {
    let mut sweep = SweepSpec::default();
    for arg in args {
        let (key, values) = arg
            .split_once('=')
            .ok_or_else(|| anyhow!("invalid --sweep '{arg}': expected DIM=V1,V2,..."))?;
        match key {
            "temperature" => sweep.temperature = parse_f32_list(values)?,
            "top_p" => sweep.top_p = parse_f32_list(values)?,
            "top_k" => sweep.top_k = parse_i32_list(values)?,
            "min_p" => sweep.min_p = parse_f32_list(values)?,
            "repeat_penalty" => sweep.repeat_penalty = parse_f32_list(values)?,
            "dry_multiplier" => sweep.dry_multiplier = parse_f32_list(values)?,
            "dynatemp_range" => sweep.dynatemp_range = parse_f32_list(values)?,
            "dynatemp_exponent" => sweep.dynatemp_exponent = parse_f32_list(values)?,
            "top_n_sigma" => sweep.top_n_sigma = parse_f32_list(values)?,
            other => anyhow::bail!(
                "unknown --sweep dimension '{other}': expected one of \
                 temperature, top_p, top_k, min_p, repeat_penalty, \
                 dry_multiplier, dynatemp_range, dynatemp_exponent, top_n_sigma"
            ),
        }
    }
    Ok(sweep)
}

fn parse_f32_list(values: &str) -> Result<Vec<f32>> {
    values
        .split(',')
        .map(|v| {
            v.trim()
                .parse::<f32>()
                .map_err(|e| anyhow!("invalid numeric value '{v}': {e}"))
        })
        .collect()
}

fn parse_i32_list(values: &str) -> Result<Vec<i32>> {
    values
        .split(',')
        .map(|v| {
            v.trim()
                .parse::<i32>()
                .map_err(|e| anyhow!("invalid integer value '{v}': {e}"))
        })
        .collect()
}

/// Resolve `--task-suite` into a [`TaskSuite`].
///
/// `"default"` selects the built-in suite. Any other value is treated as a
/// file path containing a JSON array of [`TuneTask`] values — the identical
/// array shape the GUI parses from an uploaded file — which is wrapped into
/// [`TaskSuite::Custom`].
fn load_task_suite(spec: &str) -> Result<TaskSuite> {
    if spec == "default" {
        return Ok(TaskSuite::Default);
    }
    let content = std::fs::read_to_string(spec)
        .with_context(|| format!("failed to read task suite file: {spec}"))?;
    let tasks: Vec<TuneTask> = serde_json::from_str(&content)
        .with_context(|| format!("failed to parse '{spec}' as a JSON array of task definitions"))?;
    Ok(TaskSuite::Custom { tasks })
}

// ─── benchmark list ───────────────────────────────────────────────────────────

async fn cmd_list(ctx: &CliContext, limit: i64) -> Result<()> {
    use gglib_core::ports::BenchmarkRepositoryPort as _;
    let runs = ctx
        .bench_repo
        .list_runs(limit, 0)
        .await
        .context("failed to fetch benchmark runs")?;

    if runs.is_empty() {
        println!("No benchmark runs found.");
        return Ok(());
    }

    // In a narrow terminal the id stays; the type goes first, then when it
    // started, then its status, and the outcome wraps before it goes.
    let mut table = Table::new(vec![
        Column::new("ID").right().pad(6),
        Column::new("Type").pad(8).droppable(1),
        Column::new("Started").pad(19).droppable(2),
        Column::new("Status").pad(9).droppable(3),
        Column::new("Outcome")
            .shorten(Shorten::Wrap { min: 20 })
            .droppable(4),
    ])
    .gap(2)
    .ruler('─');
    for run in &runs {
        table.row(vec![
            run.id.to_string(),
            format!("{:?}", run.run_type).to_lowercase(),
            run.created_at.format("%Y-%m-%d %H:%M:%S").to_string(),
            format!("{:?}", run.status).to_lowercase(),
            run_outcome(run),
        ]);
    }
    let laid = table.lay_out(stdout_width());
    let mut lines = laid.lines().into_iter();
    if laid.header.is_some() {
        let header = lines.next().unwrap_or_default();
        println!("{}{header}{}", style::BOLD, style::RESET);
    }
    for line in lines {
        println!("{line}");
    }
    Ok(())
}

/// The gate's outcome for a tune run, when one was recorded.
///
/// Refusals leave records too, so this reads as the activity line it is:
/// what the gate decided, with its headline number.
fn run_outcome(run: &gglib_core::domain::benchmark::run::BenchmarkRun) -> String {
    let Some(record) = run.applied_json.as_deref().and_then(|json| {
        serde_json::from_str::<gglib_core::domain::benchmark::tune::apply::ApplyRecord>(json).ok()
    }) else {
        return "—".to_owned();
    };
    if record.verdict.applies() {
        format!("{}{}{}", style::SUCCESS, record.verdict, style::RESET)
    } else {
        record.verdict.to_string()
    }
}

// ─── benchmark show ───────────────────────────────────────────────────────────

async fn cmd_show(ctx: &CliContext, run_id: i64) -> Result<()> {
    use gglib_core::ports::BenchmarkRepositoryPort as _;
    let run = ctx
        .bench_repo
        .get_run(run_id)
        .await
        .context("failed to fetch benchmark run")?
        .ok_or_else(|| anyhow!("benchmark run #{run_id} not found"))?;

    println!(
        "{BOLD}Run #{id}{RESET}",
        id = run.id,
        BOLD = style::BOLD,
        RESET = style::RESET
    );
    println!("  Type    : {:?}", run.run_type);
    println!("  Status  : {:?}", run.status);
    println!(
        "  Started : {}",
        run.created_at.format("%Y-%m-%d %H:%M:%S UTC")
    );
    if let Some(finished) = run.completed_at {
        println!("  Finished: {}", finished.format("%Y-%m-%d %H:%M:%S UTC"));
    }
    if let Some(ref err) = run.error {
        println!("  {}Error   : {}{}", style::DANGER, err, style::RESET);
    }
    if let Some(ref prompt) = run.prompt_text {
        println!("  Prompt  : {prompt}");
    }
    Ok(())
}

// ─── benchmark model ──────────────────────────────────────────────────────────

async fn cmd_model(ctx: &CliContext, model_id: i64) -> Result<()> {
    use gglib_core::ports::BenchmarkRepositoryPort as _;

    let compare_history = ctx
        .bench_repo
        .get_model_compare_history(model_id, 20)
        .await
        .context("failed to fetch compare history")?;

    let perf_history = ctx
        .bench_repo
        .get_model_perf_history(model_id, 20)
        .await
        .context("failed to fetch perf history")?;

    let summary = ctx
        .bench_repo
        .get_model_summary(model_id)
        .await
        .context("failed to fetch model summary")?;

    println!(
        "{BOLD}Model #{model_id} benchmark history{RESET}",
        BOLD = style::BOLD,
        RESET = style::RESET
    );

    if let Some(s) = summary {
        if let (Some(tg), Some(pp)) = (s.best_tg_tps, s.best_pp_tps) {
            println!(
                "  Best:  {GREEN}{tg:.1} tok/s gen{RESET}  ·  {pp:.1} tok/s prompt",
                GREEN = style::SUCCESS,
                RESET = style::RESET
            );
        }
        println!(
            "  Runs:  {} compare,  {} perf",
            s.compare_run_count, s.perf_run_count
        );
    } else {
        println!("  No benchmark data for this model yet.");
        return Ok(());
    }

    if !compare_history.is_empty() {
        println!(
            "\n{BOLD}── Compare results ──────────────────{RESET}",
            BOLD = style::BOLD,
            RESET = style::RESET
        );
        for r in &compare_history {
            let date = r.created_at.format("%Y-%m-%d %H:%M");
            let gen_tps = r
                .generation_tps
                .map_or_else(|| "—".into(), |t| format!("{t:.1} tok/s"));
            println!(
                "  {date}  gen={gen_tps}  tokens={tokens}",
                tokens = fmt_count(r.completion_tokens)
            );
        }
    }

    if !perf_history.is_empty() {
        println!(
            "\n{BOLD}── Perf results ─────────────────────{RESET}",
            BOLD = style::BOLD,
            RESET = style::RESET
        );
        for r in &perf_history {
            let date = r.created_at.format("%Y-%m-%d %H:%M");
            let backend = r.backend.as_deref().unwrap_or("cpu");
            println!(
                "  {date}  tg={tg:.1} tok/s  pp={pp:.1} tok/s  [{backend}]",
                tg = r.tg_tps,
                pp = r.pp_tps,
            );
        }
    }

    Ok(())
}

// ─── Event rendering ──────────────────────────────────────────────────────────

fn render_event(event: &BenchmarkEvent) {
    match event {
        BenchmarkEvent::ModelStarted {
            model_name,
            position,
            total,
            ..
        } => {
            eprintln!(
                "\n{BOLD}[{position}/{total}]{RESET} {model_name}",
                BOLD = style::BOLD,
                RESET = style::RESET
            );
        }

        BenchmarkEvent::ModelTextDelta { text, .. } => {
            use std::io::Write as _;
            print!("{text}");
            let _ = std::io::stdout().flush();
        }

        // stderr, as every other status line is: stdout is the answers alone.
        BenchmarkEvent::ModelThinking { seconds, .. } => {
            use std::io::IsTerminal as _;
            match thinking_line(*seconds, std::io::stderr().is_terminal()) {
                Some(line) if seconds.is_some() => eprintln!("{line}"),
                Some(line) => eprint!("{line}"),
                None => {}
            }
        }

        BenchmarkEvent::ModelComplete { result, .. } => {
            println!(); // newline after streaming text
            match result {
                BenchmarkModelResult::Compare(r) => render_compare_complete(r),
                BenchmarkModelResult::Perf(r) => render_perf_complete(r),
            }
        }

        BenchmarkEvent::ModelFailed {
            model_name, error, ..
        } => {
            eprintln!(
                "\n{DANGER}✗ {model_name}: {error}{RESET}",
                DANGER = style::DANGER,
                RESET = style::RESET
            );
        }

        BenchmarkEvent::RunComplete { run_id } => {
            eprintln!(
                "\n{SUCCESS}✓ Run #{run_id} complete{RESET}",
                SUCCESS = style::SUCCESS,
                RESET = style::RESET
            );
        }

        BenchmarkEvent::RunFailed { error } => {
            eprintln!(
                "\n{DANGER}✗ Run failed: {error}{RESET}",
                DANGER = style::DANGER,
                RESET = style::RESET
            );
        }

        BenchmarkEvent::TuneCandidateStarted {
            candidate_index,
            total,
        } => {
            eprintln!(
                "\n{BOLD}[candidate {}/{total}]{RESET}",
                candidate_index + 1,
                BOLD = style::BOLD,
                RESET = style::RESET
            );
        }

        BenchmarkEvent::TuneTaskComplete {
            task_id, passed, ..
        }
        | BenchmarkEvent::AgenticTaskComplete {
            task_id, passed, ..
        } => {
            let mark = if *passed { "✓" } else { "✗" };
            eprintln!("  {mark} {task_id}");
        }

        BenchmarkEvent::TunePruned {
            candidate_index,
            reason,
        } => {
            eprintln!("  candidate {} pruned: {reason}", candidate_index + 1);
        }

        BenchmarkEvent::TuneCandidateComplete { result } => {
            eprintln!("  composite score: {:.3}", result.composite_score);
        }

        BenchmarkEvent::AgenticArmStarted { arm, total_tasks } => {
            eprintln!(
                "\n{BOLD}[{arm} arm]{RESET} {total_tasks} tasks",
                BOLD = style::BOLD,
                RESET = style::RESET
            );
        }

        // Rendered by cmd_agentic as the final A/B table.
        BenchmarkEvent::AgenticEvalComplete { .. } => {}
    }
}

/// `thinking…` while a model reasons, and the line that overwrites it with how
/// long the reasoning took: a carriage return and a clear-line first.
///
/// Off a terminal nothing can be overwritten, so a log gets only the
/// `thought for` line, plain.
fn thinking_line(seconds: Option<f64>, terminal: bool) -> Option<String> {
    let (dim, reset) = (style::DIM, style::RESET);
    match (seconds, terminal) {
        (None, true) => Some(format!("{dim}thinking…{reset}")),
        (None, false) => None,
        (Some(s), true) => Some(format!("\r\x1b[2K{dim}thought for {s:.1}s{reset}")),
        (Some(s), false) => Some(format!("thought for {s:.1}s")),
    }
}

fn render_compare_complete(r: &ModelCompareResult) {
    eprintln!("{}", compare_complete_line(r));
}

/// A compare result's speed line. A figure the reply did not carry is a dash.
fn compare_complete_line(r: &ModelCompareResult) -> String {
    let gen_tps = r
        .generation_tps
        .map_or_else(|| "—".into(), |t| format!("{t:.1} tok/s gen"));
    let pp = r
        .prompt_tps
        .map_or_else(|| "—".into(), |t| format!("{t:.1} tok/s prompt"));
    let tokens = fmt_count(r.completion_tokens);
    let unit = if r.completion_tokens == Some(1) {
        "token"
    } else {
        "tokens"
    };
    let ms = r
        .generation_ms
        .map_or_else(|| "—".into(), |m| format!("{:.1}s", m / 1000.0));
    format!(
        "{SUCCESS}✓ {gen_tps}  ·  {pp}  ·  {tokens} {unit}  ·  {ms}{RESET}",
        SUCCESS = style::SUCCESS,
        RESET = style::RESET
    )
}

fn render_perf_complete(r: &ModelPerfResult) {
    let backend = r.backend.as_deref().unwrap_or("cpu");
    eprintln!(
        "{SUCCESS}✓ {tg:.1} tok/s gen  ·  {pp:.1} tok/s prompt  [{backend}]{RESET}",
        tg = r.tg_tps,
        pp = r.pp_tps,
        SUCCESS = style::SUCCESS,
        RESET = style::RESET
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arm_with_first_call(mean: Option<f64>, median: Option<f64>) -> ArmScores {
        ArmScores {
            tool_accuracy: 0.9,
            loop_avoidance: None,
            loop_eligible: 0,
            task_completion: 0.9,
            composite: 0.9,
            tg_tps: None,
            total_completion_tokens: None,
            total_wall_ms: 0,
            measured_wall_ms: 0,
            mean_time_to_first_tool_call_ms: mean,
            median_time_to_first_tool_call_ms: median,
            seeds: 3,
            runs: 63,
            unmeasured_runs: 0,
            transport_retries: 0,
            generated: gglib_core::domain::benchmark::tune::result::GeneratedOutput::default(),
        }
    }

    /// **The reading that flipped between two runs of the same suite.** 46 runs
    /// at ~1s and 5 at ~950s average to ~94s, which describes neither group.
    /// The warning fires on the gap, because the gap is the finding — a single
    /// figure from this population is wrong whichever one is chosen.
    #[test]
    fn a_bimodal_first_call_is_called_out() {
        let skewed = arm_with_first_call(Some(94_000.0), Some(1_029.0));
        let factor = first_call_skew(&skewed).expect("a 91x gap is reportable");
        assert!((factor - 91.0).abs() < 1.0, "got {factor}");
    }

    /// An ordinary arm says nothing. A warning that fires on every run is one
    /// nobody reads by the third report.
    #[test]
    fn an_ordinary_first_call_stays_quiet() {
        assert!(first_call_skew(&arm_with_first_call(Some(4_507.0), Some(4_100.0))).is_none());
        assert!(
            first_call_skew(&arm_with_first_call(None, None)).is_none(),
            "an arm that never called a tool has no skew to report"
        );
        assert!(
            first_call_skew(&arm_with_first_call(Some(500.0), Some(0.0))).is_none(),
            "a zero median must not divide into an infinite factor"
        );
    }

    /// The dash and the rounding are this function's; the shapes are the shared formatter's.
    #[test]
    fn a_time_is_rounded_to_a_millisecond_and_a_missing_one_is_a_dash() {
        assert_eq!(fmt_ms(None), "—");
        assert_eq!(fmt_ms(Some(335.6)), "336ms");
        assert_eq!(fmt_ms(Some(4_807.4)), "4.8s");
        assert_eq!(fmt_ms(Some(94_000.0)), "1m 34s");
    }

    fn compare_result(completion_tokens: Option<i64>) -> ModelCompareResult {
        ModelCompareResult {
            id: None,
            model_id: 1,
            run_id: Some(1),
            prompt_text: String::new(),
            system_prompt: None,
            response_text: String::new(),
            was_truncated: false,
            prompt_tokens: None,
            completion_tokens,
            prompt_ms: None,
            generation_ms: Some(7_000.0),
            prompt_tps: Some(103.7),
            generation_tps: Some(27.9),
            created_at: chrono::Utc::now(),
        }
    }

    /// A count the reply did not carry is unknown, not zero.
    #[test]
    fn a_missing_token_count_is_a_dash_not_a_zero() {
        let line = compare_complete_line(&compare_result(None));
        assert!(line.contains("·  — tokens  ·"), "{line:?}");

        let line = compare_complete_line(&compare_result(Some(31)));
        assert!(line.contains("·  31 tokens  ·"), "{line:?}");
    }

    /// The finished line returns to the start of the `thinking…` line and
    /// clears it, so the two never show side by side.
    #[test]
    fn the_thought_line_overwrites_the_thinking_line() {
        let thinking = thinking_line(None, true).expect("a terminal shows it");
        assert!(thinking.contains("thinking…"));
        assert!(!thinking.contains('\r'));
        let done = thinking_line(Some(4.06), true).expect("always said");
        assert!(done.starts_with("\r\x1b[2K"), "{done:?}");
        assert!(done.contains("thought for 4.1s"), "{done:?}");
    }

    /// A log cannot be overwritten: it gets one plain line, with no
    /// `thinking…` before it and no escapes in it.
    #[test]
    fn off_a_terminal_the_thought_line_is_plain() {
        assert_eq!(thinking_line(None, false), None);
        assert_eq!(
            thinking_line(Some(4.06), false).as_deref(),
            Some("thought for 4.1s")
        );
    }

    #[test]
    fn parses_every_sweep_dimension() {
        let args: Vec<String> = [
            "temperature=0.2,0.8",
            "top_p=0.9",
            "top_k=20,40",
            "min_p=0,0.05",
            "repeat_penalty=1.0,1.1",
            "dry_multiplier=0,0.4,0.8",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();

        let sweep = parse_sweep_args(&args).expect("all six dimensions are valid");

        assert_eq!(sweep.temperature, vec![0.2, 0.8]);
        assert_eq!(sweep.top_p, vec![0.9]);
        assert_eq!(sweep.top_k, vec![20, 40]);
        assert_eq!(sweep.min_p, vec![0.0, 0.05]);
        assert_eq!(sweep.repeat_penalty, vec![1.0, 1.1]);
        assert_eq!(sweep.dry_multiplier, vec![0.0, 0.4, 0.8]);
    }

    /// An unswept dimension is empty, which downstream reads as "don't vary
    /// this" rather than "no candidates".
    #[test]
    fn unswept_dimensions_stay_empty() {
        let args = vec!["temperature=0.5".to_owned()];
        let sweep = parse_sweep_args(&args).unwrap();

        assert_eq!(sweep.temperature, vec![0.5]);
        assert!(sweep.top_p.is_empty());
        assert!(sweep.dry_multiplier.is_empty());
    }

    /// The error names the dimension the caller got wrong *and* the valid set,
    /// since a typo is the likeliest cause.
    #[test]
    fn an_unknown_dimension_is_rejected_by_name() {
        let args = vec!["dry_base=1.75".to_owned()];
        let err = parse_sweep_args(&args).unwrap_err().to_string();

        assert!(err.contains("dry_base"), "{err}");
        assert!(err.contains("dry_multiplier"), "{err}");
    }

    #[test]
    fn a_missing_equals_is_rejected() {
        let args = vec!["temperature".to_owned()];
        let err = parse_sweep_args(&args).unwrap_err().to_string();

        assert!(err.contains("DIM=V1,V2"), "{err}");
    }

    #[test]
    fn a_non_numeric_value_is_rejected() {
        let args = vec!["temperature=0.2,hot".to_owned()];
        assert!(parse_sweep_args(&args).is_err());

        let args = vec!["top_k=20,many".to_owned()];
        assert!(parse_sweep_args(&args).is_err());
    }

    #[test]
    fn values_may_be_padded_with_spaces() {
        let sweep = parse_sweep_args(&["temperature=0.2, 0.8 ".to_owned()]).unwrap();
        assert_eq!(sweep.temperature, vec![0.2, 0.8]);
    }

    /// Negative values matter for `dry_penalty_last_n`-style integers even
    /// though it is not a dimension today, and `parse_i32_list` is shared.
    #[test]
    fn integer_lists_accept_negatives() {
        assert_eq!(parse_i32_list("-1,0,64").unwrap(), vec![-1, 0, 64]);
    }
}
