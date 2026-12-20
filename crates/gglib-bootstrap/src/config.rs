//! Configuration types for [`crate::CoreBootstrap::build`].

use std::fmt;
use std::path::PathBuf;

use gglib_core::hub_limit::OnLimit;
use gglib_core::ports::FreeBytes;

/// Configuration required to run [`crate::CoreBootstrap::build`].
///
/// The database path must be fully resolved by the caller before passing
/// this struct. The helper that resolves it (`database_path`) is deliberately
/// kept in `gglib-core::paths` so that adapters own their own path
/// strategies.
///
/// Every caller builds from [`BootstrapConfig::for_db`]: no models
/// directory, no token of its own, one connection per file, and an older
/// library refused. The daemon and the CLI also ask for the desktop's
/// connections. An app on a phone names the folder it keeps its models in
/// and its token, and has an older library set aside.
#[derive(Clone)]
pub struct BootstrapConfig {
    /// Absolute path to the `SQLite` database file.
    pub db_path: PathBuf,
    /// The directory the download manager puts every download under,
    /// whatever is stored. A caller that resolves the directory itself, as
    /// the app services' model upgrade does, does not see it.
    ///
    /// With `None` the download manager is handed no directory and asks
    /// `resolve_models_dir` as each download starts, so a running daemon's
    /// download goes where the directory resolves then, not where it
    /// resolved as the daemon started.
    pub models_dir: Option<PathBuf>,
    /// The `HuggingFace` token the Hub client, the download manager and
    /// `AppCore` are handed. It is a secret, and this config's `Debug` says
    /// only whether it holds one.
    ///
    /// It is read by the rule `HF_TOKEN`'s value is,
    /// `gglib_core::hf_token::normalised`: the spaces around it are dropped,
    /// and a blank one is no token. With `None`, or a blank one,
    /// [`crate::CoreBootstrap::build`] reads the one in the environment.
    pub hf_token: Option<String>,
    /// What the Hub client, and `AppCore` in the Hub requests it makes
    /// itself, do at Hugging Face's rate limit: a one-shot command waits it
    /// out, and a daemon surfaces it.
    pub on_hub_limit: OnLimit,
    /// How many connections the download manager fetches a large file
    /// over at once: one in [`BootstrapConfig::for_db`], and
    /// `DESKTOP_DOWNLOAD_CONNECTIONS` where the daemon and the CLI ask for
    /// it. An upgrade fetched off the queue uses the same.
    pub download_connections: usize,
    /// What tells the download manager how much room a disk has, which the
    /// daemon and the CLI read off the machine. An update fetches its files
    /// beside the old ones, and with this it is refused when they cannot fit.
    pub free_bytes: Option<FreeBytes>,
    /// What opening the database does with a library an older gglib made:
    /// refuse it in [`BootstrapConfig::for_db`].
    pub on_older_library: OnOlderLibrary,
}

/// What opening the database does with a library an older gglib made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnOlderLibrary {
    /// Refuses it and leaves it as it was (`gglib_db::setup_database`): on
    /// the desktop, whose owner is told how to move it aside.
    Refuse,
    /// Sets it aside under `<db>.old` and opens a new library
    /// (`gglib_db::setup_database_setting_aside`): on a phone, where nobody
    /// can move a file.
    SetAside,
}

impl BootstrapConfig {
    /// The database at `db_path`, with no models directory and no token: the
    /// download manager asks for the directory as each download starts, and
    /// the token is the environment's. The Hub's rate limit is surfaced, a
    /// file is fetched over one connection, and an older library is refused.
    #[must_use]
    pub const fn for_db(db_path: PathBuf) -> Self {
        Self {
            db_path,
            models_dir: None,
            hf_token: None,
            on_hub_limit: OnLimit::Surface,
            download_connections: 1,
            free_bytes: None,
            on_older_library: OnOlderLibrary::Refuse,
        }
    }
}

impl fmt::Debug for BootstrapConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BootstrapConfig")
            .field("db_path", &self.db_path)
            .field("models_dir", &self.models_dir)
            .field("has_hf_token", &self.hf_token.is_some())
            .field("on_hub_limit", &self.on_hub_limit)
            .field("download_connections", &self.download_connections)
            .field("free_bytes", &self.free_bytes)
            .field("on_older_library", &self.on_older_library)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not a token of any account.
    const FAKE_TOKEN: &str = "hf_fake_token_for_a_test";

    #[test]
    fn a_config_for_a_database_names_no_models_directory_and_no_token() {
        let config = BootstrapConfig::for_db(PathBuf::from("/data/gglib.db"));

        assert_eq!(config.db_path, PathBuf::from("/data/gglib.db"));
        assert_eq!(config.models_dir, None);
        assert_eq!(config.hf_token, None);
    }

    /// The phone builds from this and asks for nothing more, so it fetches
    /// over one connection.
    #[test]
    fn a_config_for_a_database_fetches_over_one_connection() {
        let config = BootstrapConfig::for_db(PathBuf::from("/data/gglib.db"));

        assert_eq!(config.download_connections, 1);
    }

    /// The desktop refuses an older library unless a caller asks otherwise.
    #[test]
    fn a_config_for_a_database_refuses_an_older_library() {
        let config = BootstrapConfig::for_db(PathBuf::from("/data/gglib.db"));

        assert_eq!(config.on_older_library, OnOlderLibrary::Refuse);
    }

    #[test]
    fn a_configs_debug_says_it_holds_a_token_but_not_what_it_is() {
        let config = BootstrapConfig {
            hf_token: Some(FAKE_TOKEN.to_owned()),
            ..BootstrapConfig::for_db(PathBuf::from("/data/gglib.db"))
        };

        let shown = format!("{config:?}");

        assert!(!shown.contains(FAKE_TOKEN), "{shown}");
        assert!(shown.contains("has_hf_token: true"), "{shown}");
    }
}
