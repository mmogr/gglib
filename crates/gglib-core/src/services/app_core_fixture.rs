//! An [`AppCore`] made from repositories, and a download queue when a test
//! gives one, for tests that do not ask the Hub.

use std::sync::Arc;

use super::AppCore;
use crate::download::DownloadError;
use crate::ports::huggingface::fake_hub::FakeHub;
use crate::ports::{AskedDownloads, DownloadManagerPort, FirstBytesParser, Repos};

impl AppCore {
    /// A core over `repos` with nothing else behind it. Its verification
    /// service reads the models and file rows of `repos`, and each file's
    /// role with [`FirstBytesParser`], and has a Hub that holds no
    /// repository and no queue to repair through: a test of either builds
    /// its core with [`AppCore::new`] and doubles of its own.
    #[must_use]
    pub fn bare(repos: Repos) -> Self {
        let no_queue = DownloadError::other("a bare core has no download queue");
        Self::queueing_on(repos, Arc::new(AskedDownloads::refusing(no_queue)))
    }

    /// [`AppCore::bare`], whose downloads queue on `downloads`.
    #[must_use]
    pub fn queueing_on(repos: Repos, downloads: Arc<dyn DownloadManagerPort>) -> Self {
        Self::new(
            repos,
            Arc::new(FakeHub::default()),
            downloads,
            Arc::new(FirstBytesParser),
        )
    }
}
