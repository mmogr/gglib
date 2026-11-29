#![doc = include_str!("README.md")]

mod admit;
mod cell;
mod chat;
mod door;
mod executor;
mod local;
mod press;
mod reader;
mod registry;

pub use cell::{RunSpec, Stopped};
pub use executor::RunLog;
pub use local::{Reservation, Reserved, RunEnded, RunWork};
pub use press::Presser;
pub use registry::RunRegistry;

use std::sync::Arc;

use crate::proxy::ProxyOps;

/// Milliseconds since the Unix epoch. An argument, so tests drive time.
pub(crate) type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The wall clock.
fn system_clock() -> Clock {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    })
}

/// The daemon's registry: chat runs through its own proxy, on the wall clock.
pub(crate) fn chat_registry(proxy: Arc<ProxyOps>) -> RunRegistry {
    RunRegistry::through(proxy)
}

impl RunRegistry {
    /// A registry whose chat runs go through `proxy`, on the wall clock: the
    /// daemon's, and a test's that starts an endpoint of its own.
    #[must_use]
    pub fn through(proxy: Arc<ProxyOps>) -> Self {
        let door = Arc::new(door::LocalProxy { proxy });
        let executor = Arc::new(chat::ChatExecutor::new(door));
        Self::new(executor, system_clock())
    }
}

#[cfg(test)]
#[path = "chat_scope_read_tests.rs"]
mod chat_scope_read_tests;
#[cfg(test)]
#[path = "chat_scope_tests.rs"]
mod chat_scope_tests;
#[cfg(test)]
#[path = "chat_tests.rs"]
mod chat_tests;
#[cfg(test)]
#[path = "chat_thinking_tests.rs"]
mod chat_thinking_tests;
#[cfg(test)]
#[path = "conversation_tests.rs"]
mod conversation_tests;
#[cfg(test)]
#[path = "end_tests.rs"]
mod end_tests;
#[cfg(test)]
#[path = "event_limit_tests.rs"]
mod event_limit_tests;
#[cfg(test)]
mod fake_proxy;
#[cfg(test)]
#[path = "limits_tests.rs"]
mod limits_tests;
#[cfg(test)]
#[path = "local_tests.rs"]
mod local_tests;
#[cfg(test)]
#[path = "preview_tests.rs"]
mod preview_tests;
#[cfg(test)]
#[path = "privacy_tests.rs"]
mod privacy_tests;
#[cfg(test)]
#[path = "redaction_tests.rs"]
mod redaction_tests;
#[cfg(test)]
#[path = "registry_tests.rs"]
mod registry_tests;
#[cfg(test)]
#[path = "retention_tests.rs"]
mod retention_tests;
#[cfg(test)]
#[path = "scope_tests.rs"]
mod scope_tests;
#[cfg(test)]
#[path = "settle_tests.rs"]
mod settle_tests;
#[cfg(test)]
pub(crate) mod test_executor;
#[cfg(test)]
#[path = "thinking_tests.rs"]
mod thinking_tests;
#[cfg(test)]
#[path = "wrap_up_tests.rs"]
mod wrap_up_tests;
