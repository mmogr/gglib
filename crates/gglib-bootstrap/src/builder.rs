//! [`CoreBootstrap`] — the shared composition root for all gglib adapters.

use std::sync::Arc;

use anyhow::Result;

use gglib_core::hub_limit::HubGate;
use gglib_core::ports::{
    AppEventEmitter, DownloadManagerConfig, DownloadManagerPort, GgufParserPort, HfClientPort,
    ModelRegistrarPort, Repos,
};
use gglib_core::services::AppCore;
use gglib_core::{ModelRegistrar, hf_token};
use gglib_db::{CoreFactory, setup_database, setup_database_setting_aside};
use gglib_download::{DownloadManagerDeps, build_download_manager};
// GGUF_BOOTSTRAP_EXCEPTION: Parser injected at composition root only
use gglib_gguf::GgufParser;
use gglib_hf::{DefaultHfClient, HfClientConfig};
use sqlx::SqlitePool;

use crate::built::BuiltCore;
use crate::config::{BootstrapConfig, OnOlderLibrary};

/// What `build` makes from the config's models directory and the Hub token,
/// one for each thing that holds the token. Both keep the Hub's rate limit
/// in one gate, so a limit either meets closes the allowance for the other.
struct Holders {
    /// The Hub client's config. Search, browse and the registrar's recipe
    /// lookup ask through that client.
    client_config: HfClientConfig,
    /// The download manager's config, for its transfers and the directory
    /// they go under. With no directory the manager asks for the current one
    /// as a download starts.
    download_config: DownloadManagerConfig,
}

/// Each holder, for `config`: the download manager's config names its models
/// directory, and both hold one token, or neither does.
///
/// The token is the config's, read by [`hf_token::normalised`]; when the
/// config holds none, or a blank one, it is what `env_token` reads, and
/// `env_token` is not called otherwise.
fn holders(config: &BootstrapConfig, env_token: impl FnOnce() -> Option<String>) -> Holders {
    let token = config
        .hf_token
        .as_deref()
        .and_then(hf_token::normalised)
        .or_else(env_token);
    let gate = Arc::new(HubGate::new());
    Holders {
        client_config: HfClientConfig::default()
            .with_optional_token(token.clone())
            .with_on_limit(config.on_hub_limit.clone())
            .with_gate(Arc::clone(&gate)),
        download_config: DownloadManagerConfig {
            models_directory: config.models_dir.clone(),
            hub_gate: gate,
            download_connections: config.download_connections,
            free_bytes: config.free_bytes.clone(),
            ..DownloadManagerConfig::default().with_hf_token(token)
        },
    }
}

/// Shared composition root that wires common infrastructure for all adapters.
///
/// Call [`CoreBootstrap::build`] once at adapter startup. The returned
/// [`BuiltCore`] contains every shared service; adapter-specific concerns
/// (MCP service, SSE broadcaster, proxy supervisor, etc.) are added on top
/// by the individual adapter bootstrap modules.
pub struct CoreBootstrap;

impl CoreBootstrap {
    /// Build and wire all shared infrastructure.
    ///
    /// # Arguments
    ///
    /// * `config` — The database to open, and the models directory and Hub
    ///   token of a caller that has its own.
    /// * `emitter` — Adapter-specific event emitter: the daemon passes its
    ///   SSE broadcaster, and the CLI and tests a `NoopEmitter`, having no
    ///   listener. Download events flow through this emitter to the
    ///   adapter's transport.
    ///
    /// # Errors
    ///
    /// Returns an error if the database cannot be opened, as when another
    /// generation of gglib wrote it (`gglib_db::NewerLibrary`, and
    /// `gglib_db::OlderLibrary` unless the config has it set aside), or any
    /// infrastructure component cannot be initialized.
    pub async fn build(
        config: BootstrapConfig,
        emitter: Arc<dyn AppEventEmitter>,
    ) -> Result<BuiltCore> {
        // The HuggingFace client.
        //
        // It carries the token, so a gated base repo — Llama and Gemma,
        // routinely — can answer the registrar's recipe lookup for a user
        // who has configured one. Without it the lookup 401s and the import
        // falls back to the tag guess, which is the designed degradation.
        //
        // A token the caller hands over is the one wired, unless it is
        // blank, and the environment is not read. Otherwise it is the
        // environment's, read here and nowhere else. `holders` hands it to
        // this client and to the download manager's transfers.
        let holders = holders(&config, hf_token::from_env);
        let hf_client: Arc<dyn HfClientPort> =
            Arc::new(DefaultHfClient::new(&holders.client_config));
        Self::build_over(config, holders, hf_client, emitter).await
    }

    /// [`Self::build`], over a Hub client the caller made rather than the
    /// one the config gives: everything that asks the Hub asks `hf_client`,
    /// and a download fetches each file from the address it gives
    /// (`HfClientPort::file_url`). A test's stand-in Hub is one.
    ///
    /// The token is read as [`Self::build`] reads it and handed to the
    /// download manager's transfers; what `hf_client` sends is its own
    /// affair.
    ///
    /// # Errors
    ///
    /// As [`Self::build`].
    pub async fn build_with_hub(
        config: BootstrapConfig,
        emitter: Arc<dyn AppEventEmitter>,
        hf_client: Arc<dyn HfClientPort>,
    ) -> Result<BuiltCore> {
        let holders = holders(&config, hf_token::from_env);
        Self::build_over(config, holders, hf_client, emitter).await
    }

    /// Open the database and wire everything over `hf_client`.
    async fn build_over(
        config: BootstrapConfig,
        holders: Holders,
        hf_client: Arc<dyn HfClientPort>,
        emitter: Arc<dyn AppEventEmitter>,
    ) -> Result<BuiltCore> {
        let pool = match config.on_older_library {
            OnOlderLibrary::Refuse => setup_database(&config.db_path).await?,
            OnOlderLibrary::SetAside => setup_database_setting_aside(&config.db_path).await?,
        };
        // The GGUF parser, shared: the model registrar reads headers with it,
        // as do the download manager's head read of an image model's
        // weights and capability detection.
        let gguf_parser: Arc<dyn GgufParserPort> = Arc::new(GgufParser::new());

        let Holders {
            client_config: _,
            mut download_config,
        } = holders;

        // Repositories. The model-files repository among them is the one the
        // registrar and the verification service share. The stored queue
        // size is read from them before the download manager is built, so
        // a size set before this start holds from it.
        let repos = CoreFactory::build_repos(pool.clone());
        match repos.settings.load().await {
            Ok(settings) => {
                download_config.max_queue_size = settings.effective_max_download_queue_size();
            }
            Err(e) => tracing::warn!(
                "could not read the stored download queue size, so it is {}: {e}",
                download_config.max_queue_size
            ),
        }
        let built = wire(
            pool,
            repos,
            hf_client,
            gguf_parser,
            download_config,
            emitter,
        );
        tracing::debug!(
            db_path = %config.db_path.display(),
            "CoreBootstrap: infrastructure wired successfully"
        );

        Ok(built)
    }
}

/// Everything [`CoreBootstrap::build`] wires once it has the database and the
/// Hub client.
fn wire(
    pool: SqlitePool,
    repos: Repos,
    hf_client: Arc<dyn HfClientPort>,
    gguf_parser: Arc<dyn GgufParserPort>,
    download_config: DownloadManagerConfig,
    emitter: Arc<dyn AppEventEmitter>,
) -> BuiltCore {
    // 4. Model registrar — composes model repository + GGUF parser so that
    //    both GUI and CLI download paths use the identical registration
    //    logic. It holds the Hub client to look up a model author's
    //    published sampling recipe at import time.
    let model_registrar: Arc<dyn ModelRegistrarPort> = Arc::new(
        ModelRegistrar::new(
            repos.models.clone(),
            gguf_parser.clone(),
            Arc::clone(&repos.model_files),
        )
        .with_hf_client(hf_client.clone()),
    );

    // 5. Download manager
    let downloads: Arc<dyn DownloadManagerPort> =
        Arc::new(build_download_manager(DownloadManagerDeps {
            model_registrar,
            hf_client: Arc::clone(&hf_client),
            event_emitter: emitter,
            config: download_config,
            gguf_parser: gguf_parser.clone(),
        }));

    // 6. AppCore, whose verification service checks for updates against the
    //    HF client, and whose models' updates are queued on that same manager
    let app = Arc::new(AppCore::new(
        repos.clone(),
        hf_client.clone(),
        Arc::clone(&downloads),
    ));

    BuiltCore {
        app,
        downloads,
        hf_client,
        gguf_parser,
        repos,
        pool,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A token a caller hands the bootstrap. Not a token of any account.
    const HANDED_TOKEN: &str = "hf_fake_token_handed_to_the_bootstrap";

    /// The token in the environment. Not a token of any account.
    const ENV_TOKEN: &str = "hf_fake_token_in_the_environment";

    /// A config for a database, with `models_dir` and `hf_token`.
    fn config(models_dir: Option<PathBuf>, hf_token: Option<&str>) -> BootstrapConfig {
        BootstrapConfig {
            models_dir,
            hf_token: hf_token.map(str::to_owned),
            ..BootstrapConfig::for_db(PathBuf::from("/data/gglib.db"))
        }
    }

    /// An environment that must not be read.
    fn unread() -> Option<String> {
        unreachable!("the environment was read though the config holds a token")
    }

    /// The one token the Hub client and the download manager hold, or `None`
    /// when neither holds one. The client's config shows only whether it has
    /// a token.
    fn the_token(holders: &Holders) -> Option<&str> {
        let token = holders.download_config.hf_token.as_deref();
        assert_eq!(holders.client_config.has_token(), token.is_some());
        token
    }

    #[test]
    fn a_token_in_the_config_is_wired_and_the_environment_is_not_read() {
        let holders = holders(&config(None, Some(HANDED_TOKEN)), unread);

        assert_eq!(the_token(&holders), Some(HANDED_TOKEN));
    }

    #[test]
    fn the_spaces_around_a_token_in_the_config_are_dropped() {
        let handed = format!("  {HANDED_TOKEN} \n");

        let holders = holders(&config(None, Some(&handed)), unread);

        assert_eq!(the_token(&holders), Some(HANDED_TOKEN));
    }

    /// A blank token is read as `HF_TOKEN`'s is: no token, so the config
    /// holds none of its own.
    #[test]
    fn with_a_blank_token_in_the_config_the_environments_is_wired() {
        for handed in ["", "  \t\n"] {
            let holders = holders(&config(None, Some(handed)), || Some(ENV_TOKEN.to_owned()));

            assert_eq!(the_token(&holders), Some(ENV_TOKEN), "{handed:?}");
        }
    }

    #[test]
    fn with_no_token_in_the_config_the_environments_is_wired() {
        let holders = holders(&config(None, None), || Some(ENV_TOKEN.to_owned()));

        assert_eq!(the_token(&holders), Some(ENV_TOKEN));
    }

    #[test]
    fn with_no_token_anywhere_neither_is_handed_one() {
        let holders = holders(&config(None, None), || None);

        assert_eq!(the_token(&holders), None);
    }

    /// The daemon names none. A directory named for it would be the one
    /// current as it started, and every download of its life would go under
    /// it.
    #[test]
    fn the_download_manager_is_handed_no_models_directory_of_its_own() {
        let config = BootstrapConfig::for_db(PathBuf::from("/data/gglib.db"));

        let holders = holders(&config, || Some(ENV_TOKEN.to_owned()));

        assert_eq!(holders.download_config.models_directory, None);
    }

    /// A limit the download manager meets keeps the Hub client from asking
    /// the allowance.
    #[tokio::test]
    async fn the_hub_client_and_the_downloads_keep_one_gate() {
        use gglib_core::hub_limit::{HubBucket, HubLimit};
        use gglib_core::ports::huggingface::HfPortError;
        use std::time::Duration;

        let holders = holders(&config(None, None), || None);
        holders.download_config.hub_gate.note(
            HubLimit {
                bucket: HubBucket::Api,
                remaining: 0,
                resets_in: Duration::from_mins(2),
            },
            tokio::time::Instant::now(),
        );
        // Refused without a request: no Hub is reached from a test.
        let client = DefaultHfClient::new(&holders.client_config);
        let refused = client.snapshot("owner/repo").await;

        assert!(
            matches!(
                refused,
                Err(HfPortError::RateLimited {
                    bucket: HubBucket::Api,
                    ..
                })
            ),
            "got {refused:?}"
        );
    }

    /// The connections the config asks for are the download manager's.
    #[test]
    fn the_configs_connections_are_the_download_managers() {
        let config = BootstrapConfig {
            download_connections: 7,
            ..BootstrapConfig::for_db(PathBuf::from("/data/gglib.db"))
        };

        let holders = holders(&config, || None);

        assert_eq!(holders.download_config.download_connections, 7);
    }

    #[test]
    fn a_models_directory_in_the_config_is_the_download_managers() {
        let models_dir = PathBuf::from("/container/models");

        let holders = holders(&config(Some(models_dir.clone()), None), || None);

        assert_eq!(holders.download_config.models_directory, Some(models_dir));
    }
}

#[cfg(test)]
#[path = "builder_limit_tests.rs"]
mod limit_tests;

#[cfg(test)]
#[path = "builder_older_library_tests.rs"]
mod older_library_tests;
