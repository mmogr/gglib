//! A log a test reads back.
//!
//! A test that says what does or does not reach a log line takes the lines
//! from here: [`LogCapture::start`] for a test that awaits, [`logged`] for
//! one call. Compiled for tests only: in this crate's own, and in another
//! crate's through the `test-utils` feature.

use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use tracing::dispatcher::DefaultGuard;
use tracing::subscriber::NoSubscriber;
use tracing::{Dispatch, Level};

/// Every line logged on this thread, at every level, from [`Self::start`]
/// until this is dropped.
///
/// The capture is the thread's default subscriber for as long as it lives, so
/// it holds what a `#[test]` logs, and what a `#[tokio::test]` logs on its one
/// thread. Work sent to another thread logs elsewhere.
pub struct LogCapture {
    lines: Lines,
    // Dropped in this order: the thread's default goes back first, and the
    // two dispatchers after it.
    _default: DefaultGuard,
    _capture: Dispatch,
    _second: Dispatch,
}

impl LogCapture {
    /// Start keeping what this thread logs.
    #[must_use]
    pub fn start() -> Self {
        let lines = Lines::default();
        let writer = lines.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(Level::TRACE)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        // Other tests in the same process reach the same log lines on other
        // threads. With one dispatcher registered, tracing-core decides a new
        // callsite's interest from the default of whichever thread reaches it
        // first, which is none there, and caches "never": the line is then
        // off for this thread too, and a test that looks for what must not be
        // logged passes without having looked. A second registered dispatcher
        // makes tracing-core ask every registered one, the capture included.
        let capture = Dispatch::new(subscriber);
        let second = Dispatch::new(NoSubscriber::default());
        let default = tracing::dispatcher::set_default(&capture);
        tracing::callsite::rebuild_interest_cache();
        Self {
            lines,
            _default: default,
            _capture: capture,
            _second: second,
        }
    }

    /// What has been logged so far.
    #[must_use]
    pub fn text(&self) -> String {
        let bytes = self.lines.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// What `during` returns, and what it logged on this thread.
pub fn logged<T>(during: impl FnOnce() -> T) -> (T, String) {
    let capture = LogCapture::start();
    let returned = during();
    (returned, capture.text())
}

/// The bytes the capture's subscriber wrote.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<u8>>>);

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_call_logs_is_read_back_at_every_level() {
        let ((), log) = logged(|| {
            tracing::trace!("a trace line");
            tracing::error!(field = 7, "an error line");
        });
        assert!(log.contains("a trace line"), "{log}");
        assert!(log.contains("an error line"), "{log}");
        assert!(log.contains("field=7"), "{log}");
    }

    #[test]
    fn a_line_logged_before_the_start_is_not_kept() {
        tracing::info!("before");
        let capture = LogCapture::start();
        tracing::info!("during");
        let kept = capture.text();
        assert!(kept.contains("during"), "{kept}");
        assert!(!kept.contains("before"), "{kept}");
    }
}
