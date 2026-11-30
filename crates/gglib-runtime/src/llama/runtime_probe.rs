//! Ask the installed llama-server what it is.
//!
//! The counterpart to GGUF capability detection: that reads a *model* file and
//! produces [`GgufCapabilities`]; this runs the *binary* and produces
//! [`RuntimeCapabilities`]. Both answer the same shape of question — what can
//! this thing do, and therefore what should gglib do differently — and both
//! must answer it before a launch, not during a request.
//!
//! # Why a cache
//!
//! A binary's version cannot change while it sits on disk, but a probe costs a
//! process spawn, and the launch path is already latency-sensitive enough that
//! [`admission`] exists to keep swaps off the critical path. The result is
//! memoized per binary path so repeat launches — the common case, since one
//! binary serves every model — pay for it once per process.
//!
//! Keying on the path rather than a global slot is what keeps a source build
//! under test and an installed release from being mistaken for each other when
//! both are exercised in one process.
//!
//! # Failure is a result, not an error
//!
//! Every failure mode — binary missing, non-zero exit, unreadable banner —
//! produces [`RuntimeCapabilities::unknown`] rather than an `Err`. A probe
//! exists to *inform* compensation decisions, and the answer to "we could not
//! tell" is already well-defined: compensate. Returning an error would make
//! every caller re-derive that policy, and would let a probe failure block a
//! launch that would otherwise have worked exactly as it always has.
//!
//! [`GgufCapabilities`]: gglib_core::GgufCapabilities
//! [`admission`]: crate::process::admission

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use gglib_core::domain::RuntimeCapabilities;
use gglib_core::utils::process::bounded::{PROBE_WAIT, failure_of, run_bounded};
use tracing::{debug, warn};

use crate::engine_env::engine_cmd;

/// Memoized probe results, keyed by binary path, each with the
/// [`Fingerprint`] of the file it was taken from.
///
/// `std::sync::Mutex` around a small map, matching the lock discipline used
/// elsewhere for this shape of cache: every critical section is a couple of
/// map operations with no `.await` inside.
static PROBE_CACHE: Mutex<Option<HashMap<PathBuf, (Fingerprint, RuntimeCapabilities)>>> =
    Mutex::new(None);

/// What a binary was when it was probed: its modification time and length,
/// `None` for a file that could not be read. An install that replaces the
/// binary changes it, so the next probe runs the new one instead of
/// answering for the old.
type Fingerprint = Option<(SystemTime, u64)>;

fn fingerprint(binary: &Path) -> Fingerprint {
    let metadata = std::fs::metadata(binary).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

/// Probe `binary` for its version, memoizing the result per path for as
/// long as the file there stays the same.
///
/// Never fails: an unprobeable binary yields [`RuntimeCapabilities::unknown`],
/// which claims no capabilities and therefore leaves every compensation on.
pub fn probe(binary: &Path) -> RuntimeCapabilities {
    if let Some(hit) = cached(binary) {
        return hit;
    }

    // Taken before the probe: a binary replaced while it answers is then
    // probed again next time, instead of its old answer being kept for the
    // new file.
    let before = fingerprint(binary);
    let caps = probe_uncached(binary);

    if caps.is_identified() {
        debug!(
            binary = %binary.display(),
            build = ?caps.build,
            flags = ?caps.flags,
            "probed llama-server capabilities"
        );
    } else if let Some(name) = caps.unnumbered_source_build() {
        warn!(
            binary = %binary.display(),
            version_line = %caps.version_line,
            "llama-server is an {name} ({})",
            RuntimeCapabilities::UNNUMBERED_REASON
        );
    } else {
        // Worth a warning rather than a debug: the banner said nothing gglib
        // can read, and this line is where that shows.
        warn!(
            binary = %binary.display(),
            version_line = %caps.version_line,
            "could not identify llama-server build; assuming no native capabilities"
        );
    }

    store(binary, before, &caps);
    caps
}

/// Run the binary and interpret its banner, with no cache involvement.
fn probe_uncached(binary: &Path) -> RuntimeCapabilities {
    if !binary.exists() {
        return RuntimeCapabilities::unknown("binary not found");
    }

    // A failed run is worded as the engine's status words it: a missing
    // library is named as one, not as a bare exit status.
    let output = match run_bounded(engine_cmd(binary).arg("--version"), PROBE_WAIT) {
        Ok(output) if output.status.success() => output,
        run => {
            let failure = failure_of(&run).map(|f| f.to_string()).unwrap_or_default();
            return RuntimeCapabilities::unknown(format!("probe failed: {failure}"));
        }
    };

    // Which stream carries llama.cpp's version banner varies by build, so both
    // are read. stderr first: when a build prints to both, the banner is the
    // one on stderr and stdout carries help text.
    let stderr = String::from_utf8_lossy(&output.stderr);
    let caps = RuntimeCapabilities::from_version_output(&stderr);
    if caps.is_identified() {
        return caps;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let caps = RuntimeCapabilities::from_version_output(&stdout);
    if caps.is_identified() {
        return caps;
    }

    // Neither stream parsed. Prefer a non-empty banner for the record so the
    // stored value shows what the binary actually said.
    if stderr.trim().is_empty() {
        RuntimeCapabilities::from_version_output(&stdout)
    } else {
        RuntimeCapabilities::from_version_output(&stderr)
    }
}

/// The cached result for `binary`, if one was taken of the file there now.
fn cached(binary: &Path) -> Option<RuntimeCapabilities> {
    let now = fingerprint(binary);
    let (then, caps) = PROBE_CACHE.lock().ok()?.as_ref()?.get(binary).cloned()?;
    (then == now).then_some(caps)
}

/// Memoize `caps` for `binary` as it was when the probe began.
fn store(binary: &Path, probed: Fingerprint, caps: &RuntimeCapabilities) {
    if let Ok(mut guard) = PROBE_CACHE.lock() {
        guard
            .get_or_insert_with(HashMap::new)
            .insert(binary.to_path_buf(), (probed, caps.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gglib_core::domain::RuntimeFlags;

    /// The policy this module exists to guarantee: a binary that is not there
    /// claims nothing, so callers keep compensating.
    #[test]
    fn a_missing_binary_probes_as_unidentified() {
        let caps = probe_uncached(Path::new("/nonexistent/llama-server"));

        assert!(!caps.is_identified());
        assert!(!caps.has(RuntimeFlags::PEG_NATIVE_TOOL_CALLS));
        assert_eq!(caps.version_line, "binary not found");
    }

    /// A probe must never panic on a path that exists but is not a runnable
    /// llama-server — a directory is the cheapest such path to construct.
    #[test]
    fn a_non_executable_path_probes_as_unidentified() {
        let dir = tempfile::tempdir().expect("tempdir");
        let caps = probe_uncached(dir.path());

        assert!(!caps.is_identified());
    }

    /// An install that replaces the binary is probed again: the cache holds
    /// what the file was, not only where it is.
    #[test]
    fn a_replaced_binary_is_probed_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let install = |banner: &str| {
            gglib_test_proc::install(dir.path(), "llama-server", &format!("eprint {banner}"))
        };
        let path = install("version: 11429 (d812350)");
        let first = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .expect("the first install's time");
        assert_eq!(probe(&path).build, Some(11429));

        // The next release, put where the first was. The stand-in is one
        // program whatever it is told to print, so its length cannot differ
        // as a real release's does, and a copy can carry its source's time:
        // the file is given a later time, as an install's write gives it.
        assert_eq!(install("version: 11870 (74bca39)"), path);
        set_modified(&path, first + std::time::Duration::from_secs(10));

        assert_eq!(probe(&path).build, Some(11870));
    }

    /// Give the file at `path` the modified time `when`.
    ///
    /// Through a handle that cannot write where the system allows it: Linux
    /// will not start a program while any process holds it open for writing.
    /// Windows sets a time only through one that can.
    fn set_modified(path: &Path, when: SystemTime) {
        let file = if cfg!(windows) {
            std::fs::OpenOptions::new().write(true).open(path)
        } else {
            std::fs::File::open(path)
        }
        .expect("open the binary");
        file.set_modified(when).expect("set the binary's time");
    }

    /// Caching must round-trip through the real `probe` entry point, and a
    /// second call must not change the answer.
    #[test]
    fn repeat_probes_agree() {
        let path = Path::new("/nonexistent/llama-server-cache-test");

        let first = probe(path);
        let second = probe(path);

        assert_eq!(first, second);
        assert!(!second.is_identified());
    }
}
