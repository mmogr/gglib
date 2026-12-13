//! CLI bootstrap - the composition root for the CLI adapter.
//!
//! Shared infrastructure (DB, download manager, model registrar,
//! verification service, …) is wired by [`gglib_bootstrap::CoreBootstrap`].
//! This module is the only place where CLI-specific concerns are added on
//! top: the console the progress bars draw on, the MCP service, and the
//! shared HTTP client.

use std::sync::Arc;

use anyhow::Result;
use gglib_bootstrap::{BootstrapConfig, BuiltCore, CoreBootstrap};
use gglib_core::hub_limit::OnLimit;
use gglib_core::ports::{
    AppEventEmitter, DESKTOP_DOWNLOAD_CONNECTIONS, DownloadManagerPort, GgufParserPort,
    HfClientPort, ModelCatalogPort, NoopEmitter, SettingsRepository,
};
use gglib_core::services::{AppCore, CatalogPortImpl};
use gglib_db::{SqliteBenchmarkRepository, SqliteLoopGuardTripLog};
use gglib_mcp::McpService;

use crate::commands::Commands;
use crate::console::CliConsole;
use crate::daemon_client::LibraryChanges;

// Path utilities from core
use gglib_core::paths::database_path;

/// Fully composed application context for CLI commands.
///
/// This struct owns all the infrastructure and provides access to
/// the `AppCore` for command handlers.
pub struct CliContext {
    /// The core application facade.
    pub app: Arc<AppCore>,
    /// MCP service for managing MCP servers.
    pub mcp: Arc<McpService>,
    /// Download manager for model downloads.
    pub downloads: Arc<dyn DownloadManagerPort>,
    /// The one `HuggingFace` client, holding the Hub token: the client the
    /// registrar and the download manager ask through, and the one
    /// `model search` and `browse` search with.
    pub hf_client: Arc<dyn HfClientPort>,
    /// GGUF parser for file validation and metadata extraction.
    pub gguf_parser: Arc<dyn GgufParserPort>,
    /// Shared model catalog, for `gglib_core::request_pipeline::resolve`.
    ///
    /// Commands that compose an agent loop need the target model's
    /// capabilities, tags and inference defaults; resolving them through this
    /// port is what keeps the CLI in step with the proxy.
    pub catalog: Arc<dyn ModelCatalogPort>,
    /// Shared HTTP client for LLM adapter calls.
    ///
    /// Constructed once at bootstrap and cloned into each agent session so that
    /// TCP connections to llama-server are pooled across REPL turns, matching
    /// the connection-pooling behaviour of the Axum handler.
    pub http_client: reqwest::Client,
    /// Benchmark run repository for compare and perf results.
    pub bench_repo: Arc<SqliteBenchmarkRepository>,
    /// The loop guard's log, read straight from this machine's database, so
    /// `gglib proxy trips` answers whether or not a daemon is running.
    pub loop_guard_trips: Arc<SqliteLoopGuardTripLog>,
    /// Settings repository for user preferences and inference defaults.
    pub settings_repo: Arc<dyn SettingsRepository>,
    /// The console progress bars are drawn on.
    ///
    /// The download monitors draw the queue on it, and the interactive one
    /// suspends it while prompting for additional model IDs.
    pub console: Arc<CliConsole>,
    /// What this command's `ModelOps` change in the library, kept for the
    /// daemon that serves it: `handlers::model::one_shot_model_ops` emits
    /// into it, and `handlers::model::dispatch` has the daemon told.
    pub(crate) library_changes: Arc<LibraryChanges>,
}

/// Bootstrap the CLI application to run `command`.
///
/// Delegates all shared wiring to [`CoreBootstrap::build`] and adds the
/// CLI-specific layer: the console, the MCP service, and the shared HTTP
/// client. The Hub is asked as `command` asks it: a one-shot command waits
/// out its rate limit, and any other surfaces it
/// ([`on_hub_limit`](crate::hub_wait::on_hub_limit)).
pub async fn bootstrap(command: &Commands) -> Result<CliContext> {
    // Resolve paths/env up-front so BootstrapConfig holds only resolved data.
    let bootstrap_config = BootstrapConfig::for_db(database_path()?);
    let (ctx, upgraded_from) = bootstrap_with(bootstrap_config, Some(command)).await?;
    if upgraded_from.is_some() {
        crate::hand_over::say_who_is_left_behind();
    }
    Ok(ctx)
}

/// [`bootstrap`] over the database `bootstrap_config` names, so a test can
/// point it at a temporary directory, asking the Hub as `command` does
/// (with none, its rate limit is surfaced). With the context, the schema
/// generation the library was upgraded from, when this upgraded it.
pub(crate) async fn bootstrap_with(
    bootstrap_config: BootstrapConfig,
    command: Option<&Commands>,
) -> Result<(CliContext, Option<i64>)> {
    // The console owns the progress bars and routes log lines around them.
    // The CLI subscribes to no application events: a download monitor reads
    // the queue snapshot it draws, from the daemon or from the download
    // manager, so the shared bootstrap is handed an emitter that drops them.
    let console = Arc::new(CliConsole::new());
    let emitter: Arc<dyn AppEventEmitter> = Arc::new(NoopEmitter::new());
    let bootstrap_config = core_config(bootstrap_config, command, &console);

    let BuiltCore {
        app,
        downloads,
        hf_client,
        gguf_parser,
        repos,
        pool,
        upgraded_from,
    } = CoreBootstrap::build(bootstrap_config, emitter).await?;

    let bench_repo = Arc::new(SqliteBenchmarkRepository::new(pool.clone()));
    let loop_guard_trips = Arc::new(SqliteLoopGuardTripLog::new(pool));

    let mcp = Arc::new(McpService::new(repos.mcp_servers.clone()));

    let ctx = CliContext {
        app,
        mcp,
        downloads,
        hf_client,
        gguf_parser,
        catalog: Arc::new(CatalogPortImpl::new(repos.models)),
        http_client: gglib_proxy::loopback::client(),
        bench_repo,
        loop_guard_trips,
        settings_repo: repos.settings,
        console,
        library_changes: Arc::default(),
    };
    Ok((ctx, upgraded_from))
}

/// `config` as the CLI builds its core from it: the Hub asked as `command`
/// asks it, and a large file fetched over the desktop's connections.
fn core_config(
    config: BootstrapConfig,
    command: Option<&Commands>,
    console: &Arc<CliConsole>,
) -> BootstrapConfig {
    BootstrapConfig {
        on_hub_limit: command.map_or_else(OnLimit::default, |command| {
            crate::hub_wait::on_hub_limit(command, console)
        }),
        download_connections: DESKTOP_DOWNLOAD_CONNECTIONS,
        ..config
    }
}

/// [`bootstrap_with`] over a fresh database in `dir`, for a test.
#[cfg(test)]
pub(crate) async fn test_context(dir: &std::path::Path) -> CliContext {
    bootstrap_with(BootstrapConfig::for_db(dir.join("gglib.db")), None)
        .await
        .expect("the database opens")
        .0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every CLI path builds its core through `bootstrap_with`, which asks
    /// for the desktop's connections.
    #[test]
    fn the_cli_fetches_over_the_desktops_connections() {
        let config = BootstrapConfig::for_db(std::path::PathBuf::from("/data/gglib.db"));

        let config = core_config(config, None, &Arc::new(CliConsole::new()));

        assert_eq!(config.download_connections, 16);
    }
}
