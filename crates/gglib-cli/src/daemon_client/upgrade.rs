//! A model's upgrade, on a [`DaemonHandle`]: the daemon queues the download
//! on its own queue, where `gglib model download` queues, so it is run and
//! can be followed there.

use std::time::Duration;

use anyhow::Result;
use gglib_core::download::DownloadId;

use super::wire::UpgradeQueuedDto;
use super::{DaemonHandle, paths};
use gglib_core::hub_limit::LimitNotice;

impl DaemonHandle {
    /// Have the daemon queue the upgrade of model `model_id`, and answer the
    /// download's ID. At the Hub's rate limit it waits, saying so on
    /// `notice`, and asks again.
    pub(crate) async fn queue_upgrade(
        &self,
        model_id: i64,
        notice: &LimitNotice,
    ) -> Result<DownloadId> {
        let queue = || {
            self.post(&paths::model_upgrade_path(model_id))
                .timeout(Duration::from_mins(2))
        };
        let response = Self::sent_past_the_hubs_limit(queue, notice).await?;
        let queued: UpgradeQueuedDto = Self::expect_ok(response).await?.json().await?;
        Ok(DownloadId::from(queued.id.as_str()))
    }
}

#[cfg(test)]
#[path = "upgrade_tests.rs"]
mod tests;
