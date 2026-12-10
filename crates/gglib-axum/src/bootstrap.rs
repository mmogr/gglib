//! Axum server bootstrap - the composition root for the Axum web adapter.
//!
//! Shared infrastructure (DB, runner, GGUF parser, model registrar/files,
//! HF client, download manager, model verification, AppCore-with-verification)
//! is wired by [`gglib_bootstrap::CoreBootstrap`]. This module adds the
//! Axum-specific layer on top: the SSE broadcaster (which doubles as the
//! `AppEventEmitter` for the shared bootstrap), the MCP service, the seven
//! domain ops, and the proxy crash watcher.

use std::sync::Arc;

use anyhow::Result;
use gglib_app_services::{
    AppServices, BenchmarkOps, DownloadOps, McpOps, ModelOps, ProxyOps, RemoteOps, ServerOps,
    ServiceGraphParams, SettingsOps, SetupOps, build_service_graph,
};
use gglib_bootstrap::{BootstrapConfig, BuiltCore, CoreBootstrap};
use gglib_core::ports::{
    AppEventEmitter, DESKTOP_DOWNLOAD_CONNECTIONS, HfClientPort, ImageGenerationPort,
    ModelCatalogPort, ModelRuntimePort,
};
use gglib_core::services::AppCore;
use gglib_db::{
    LoopGuardTripWriter, SqliteBenchmarkRepository, SqliteLoopGuardTripLog, fill_header_facts_once,
    repair_at_daemon_start,
};
use gglib_mcp::McpService;

use crate::config::ServerConfig;
use crate::sse::SseBroadcaster;

// Path utilities from core
use gglib_core::paths::{data_root, database_path, resolve_models_dir, resource_root};

/// Application context for the Axum adapter.
///
/// This struct holds all initialized services for the web server.
pub struct AxumContext {
    // 7 domain ops
    pub models: Arc<ModelOps>,
    pub servers: Arc<ServerOps>,
    pub downloads: Arc<DownloadOps>,
    pub settings: Arc<SettingsOps>,
    /// Named `mcp_ops` to avoid clashing with `mcp: Arc<McpService>` below.
    pub mcp_ops: Arc<McpOps>,
    pub proxy: Arc<ProxyOps>,
    /// The remote tunnel (ADR 0012).
    pub remote: Arc<RemoteOps>,
    /// Replies the daemon owns until they end.
    pub runs: Arc<gglib_app_services::RunRegistry>,
    pub setup: Arc<SetupOps>,
    /// The core application facade.
    pub core: Arc<AppCore>,
    /// MCP service for managing MCP servers.
    pub mcp: Arc<McpService>,
    /// `HuggingFace` client for model discovery.
    pub hf_client: Arc<dyn HfClientPort>,
    /// SSE broadcaster for real-time events.
    pub sse: Arc<SseBroadcaster>,
    /// Shared HTTP client for outbound requests (LLM completion, HF, etc.).
    ///
    /// Storing a single `reqwest::Client` here keeps one connection pool for
    /// the entire process lifetime.  Handlers clone the client cheaply (it is
    /// internally `Arc`-backed).
    pub http_client: reqwest::Client,
    /// Concurrency limiter for agent runs.
    ///
    /// Each agent run holds one permit until it ends — preventing resource
    /// exhaustion from parallel loops that each consume LLM inference time
    /// and tool I/O. Taken through [`agent_line`](Self::agent_line).
    pub agent_semaphore: Arc<tokio::sync::Semaphore>,
    /// The line a paired device's run waits in for one of
    /// `agent_semaphore`'s permits when all are taken. This machine's own
    /// turn is refused 429 instead.
    pub(crate) agent_line: Arc<crate::handlers::agent::SlotLine>,
    /// Benchmark run repository for compare and perf results.
    ///
    /// Stored directly in `AxumContext` (alongside `benchmark`) so history
    /// handlers can query past runs without going through `BenchmarkOps`.
    pub bench_repo: Arc<SqliteBenchmarkRepository>,
    /// The loop guard's batched writer (#1052): the sink every proxy this
    /// context starts records into. Owned here rather than by a proxy run, so
    /// it outlives a proxy restart; the daemon's teardown writes what it holds.
    pub loop_guard_trip_writer: Arc<LoopGuardTripWriter>,
    /// The loop guard's log read back: what the daemon's route answers with,
    /// from the same database the writer writes to.
    pub loop_guard_trips: Arc<SqliteLoopGuardTripLog>,
    /// Benchmark operations: `run_compare` and `run_perf` with SSE streaming.
    pub benchmark: Arc<BenchmarkOps>,
    /// Shared `ModelRuntimePort` wrapping the one `ProcessManager`.
    ///
    /// Injected into `ProxyOps` and (in Phase 2) `BenchmarkOps` so that a
    /// single admission queue governs every llama-server on the machine — which
    /// is what makes the VRAM budget knowable rather than a race.
    pub runtime: Arc<dyn ModelRuntimePort>,
    /// Shared model catalog, for `gglib_core::request_pipeline::resolve`.
    ///
    /// Handlers that compose an agent loop need the target model's
    /// capabilities, tags and inference defaults; resolving them through this
    /// port is what keeps those surfaces in step with the proxy.
    pub catalog: Arc<dyn ModelCatalogPort>,
    /// Drawing, for `/api/images/generations`: the service graph's one
    /// `sd-server` job driver.
    pub images: Arc<dyn ImageGenerationPort>,
    /// Cancellation token that stops the daemon when this context is hosted by
    /// [`run_daemon`](crate::daemon::run_daemon), and bounds `/api/events`.
    /// `None` in every other host (tests, embedded), where there is no graceful
    /// shutdown to block and `POST /api/daemon/shutdown` answers 409.
    pub daemon_shutdown: Option<tokio_util::sync::CancellationToken>,
}

/// Bootstrap the Axum server with all services.
#[expect(
    clippy::too_many_lines,
    reason = "the daemon's paths and services, resolved and built once, in dependency \
              order, top to bottom"
)]
pub async fn bootstrap(config: ServerConfig) -> Result<AxumContext> {
    // A unit test's context resolves every path in a data root of its own:
    // one that starts its endpoint with the prompt cache on disk would
    // otherwise keep and evict slot files in the user's own folder, beside
    // their pidfiles and logs. The one place every such test passes.
    #[cfg(test)]
    gglib_core::paths::isolate_data_root();
    // Log resolved paths at startup for diagnostics. The models directory is
    // the one current now, and is not kept: each download asks again as it
    // starts.
    let db_path = match &config.db_path {
        Some(path) => path.clone(),
        None => database_path()?,
    };
    let data_root_path = data_root()?;
    let resource_root_path = resource_root()?;
    let models_resolution = resolve_models_dir(None)?;

    tracing::info!(
        target: "gglib.paths",
        database_path = %db_path.display(),
        data_root = %data_root_path.display(),
        resource_root = %resource_root_path.display(),
        models_dir = %models_resolution.path.display(),
        models_source = ?models_resolution.source,
        llama_server_path = %config.llama_server_path.display(),
        sd_server_path = %config.sd_server_path.display(),
        "Axum bootstrap resolved paths"
    );

    // 1. SSE broadcaster — doubles as AppEventEmitter for the shared bootstrap,
    //    which is also the sink the download manager emits into.
    let sse = Arc::new(SseBroadcaster::with_defaults());

    // 2. Shared infrastructure via gglib-bootstrap.
    let bootstrap_config = core_config(db_path);
    let emitter: Arc<dyn AppEventEmitter> = sse.clone();
    let BuiltCore {
        app: core,
        downloads,
        hf_client,
        gguf_parser,
        repos,
        pool,
        upgraded_from: _,
    } = CoreBootstrap::build(bootstrap_config, emitter).await?;

    // 3. Bootstrap capabilities for existing models (idempotent; fine to run
    //    after AppCore has verification attached).
    if let Err(e) = core.models().bootstrap_capabilities().await {
        tracing::warn!("Failed to bootstrap model capabilities: {}", e);
    }

    // 3b. What only the daemon may put right in the database, once, at
    //     startup: this is the one long-lived process, and the CLI opens the
    //     same database on every invocation.
    repair_at_daemon_start(&pool).await;

    // 3c. The type and bits per weight of the models added before they were
    //     kept, read once per library from their files. Beside the start, not
    //     before it: a slow disk must not keep the daemon from answering.
    let (pass_pool, pass_parser) = (pool.clone(), Arc::clone(&gguf_parser));
    tokio::spawn(async move {
        match fill_header_facts_once(&pass_pool, pass_parser).await {
            Ok(None | Some(0)) => {}
            Ok(Some(filled)) => {
                tracing::info!(filled, "read the type of models added before it was kept");
            }
            Err(e) => tracing::warn!("Failed to read the models' types from their headers: {e}"),
        }
    });

    // 4. MCP service.
    let mcp = Arc::new(McpService::new(repos.mcp_servers.clone()));
    if let Err(e) = mcp.initialize().await {
        tracing::warn!("MCP initialisation failed — tools may be unavailable: {e}");
    }

    // 5. Build the shared domain-ops graph.
    //
    // Assembly lives in gglib-app-services, which owns every `*Ops` type and so
    // knows how they fit together; only genuinely Axum-shaped wiring stays here.
    let bench_repo = Arc::new(SqliteBenchmarkRepository::new(pool.clone()));
    let loop_guard_trip_writer = LoopGuardTripWriter::spawn(pool.clone());
    let loop_guard_trips = Arc::new(SqliteLoopGuardTripLog::new(pool.clone()));

    let AppServices {
        models,
        servers,
        downloads: download_ops,
        settings,
        mcp_ops,
        proxy,
        remote,
        runs,
        setup,
        benchmark,
        proxy_supervisor: _,
        model_repo: _,
        catalog,
        runtime,
        images,
    } = build_service_graph(ServiceGraphParams {
        core: Arc::clone(&core),
        repos: repos.clone(),
        downloads: downloads.clone(),
        hf_client: hf_client.clone(),
        gguf_parser,
        mcp: mcp.clone(),
        emitter: sse.clone(),
        bench_repo: Arc::clone(&bench_repo) as Arc<dyn gglib_core::ports::BenchmarkRepositoryPort>,
        loop_guard_trips: Arc::clone(&loop_guard_trip_writer)
            as Arc<dyn gglib_core::ports::LoopGuardTripSink>,
        base_port: config.base_port,
        llama_server_path: config.llama_server_path.clone(),
        sd_server_path: config.sd_server_path.clone(),
        device_keys_path: config.device_keys_path.clone(),
    })
    .await?;

    crate::proxy_watch::spawn(&proxy, &sse);
    let agent_semaphore = Arc::new(tokio::sync::Semaphore::new(
        config.max_concurrent_agent_loops,
    ));
    let agent_line = Arc::new(crate::handlers::agent::SlotLine::new(
        Arc::clone(&agent_semaphore),
        crate::handlers::agent::AGENT_SLOT_LINE,
        crate::handlers::agent::AGENT_SLOT_WAIT,
    ));

    Ok(AxumContext {
        models,
        servers,
        downloads: download_ops,
        settings,
        mcp_ops,
        proxy,
        remote,
        runs,
        setup,
        core,
        mcp,
        hf_client,
        sse,
        http_client: gglib_proxy::loopback::client(),
        agent_semaphore,
        agent_line,
        bench_repo,
        loop_guard_trip_writer,
        loop_guard_trips,
        benchmark,
        runtime,
        catalog,
        images,
        daemon_shutdown: None,
    })
}

/// The config the daemon builds its core from: the database at `db_path`,
/// and a large file fetched over the desktop's connections.
fn core_config(db_path: std::path::PathBuf) -> BootstrapConfig {
    BootstrapConfig {
        download_connections: DESKTOP_DOWNLOAD_CONNECTIONS,
        ..BootstrapConfig::for_db(db_path)
    }
}

#[cfg(test)]
#[path = "bootstrap_tests.rs"]
mod bootstrap_tests;
