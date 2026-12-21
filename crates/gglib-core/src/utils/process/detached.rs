//! Starting the service, so it outlives the command that started it.
//!
//! The CLI and the desktop app both start `gglib daemon run` this way, and
//! nothing else in the workspace sets the process group or the creation
//! flags (clippy.toml).
//!
//! What keeps the service apart from the terminal that started it:
//!
//! - **macOS and Linux:** a process group of its own, so the terminal's
//!   Ctrl-C and hang-up go to the command in front, not to the service.
//! - **Windows:** `CREATE_NO_WINDOW`, set here beside the process group,
//!   gives the service a console of its own with no window. The terminal's
//!   Ctrl-C and its close button reach only the processes on the terminal's
//!   own console. The starting command's
//!   standard handles, a capturing caller's pipe among them, are kept from
//!   the service by [`super::host::prepare`], which `main` calls first.
//!
//! A service that stops as it starts, as one refused its library does, says
//! why in its log and nowhere else. [`log_end`] and [`said_since`] read back
//! what it wrote there, for a caller that waits for it to answer.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// The most of a log [`said_since`] reads back, in bytes: room for a
/// refusal that names its library's path three times, and the lines before
/// it.
pub const SAID_LIMIT: u64 = 4096;

/// Start `command` as the service: with no input, writing to `log`, and
/// detached from the command that started it.
///
/// `command` comes from [`super::cmd`], with the service's arguments.
pub fn spawn_daemon(mut command: Command, log: &File) -> std::io::Result<Child> {
    command
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?);

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        #[expect(
            clippy::disallowed_methods,
            reason = "the service's process group is set here and nowhere else"
        )]
        command.process_group(0);
    }

    // The flag `cmd` has already set, set again so the service is detached
    // here whatever made `command`.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        #[expect(
            clippy::disallowed_methods,
            reason = "the service's creation flags are set here, beside its process group"
        )]
        command.creation_flags(super::CREATE_NO_WINDOW);
    }

    command.spawn()
}

/// Where `log` ends now: what a service started after this writes is read
/// back from here ([`said_since`]). An unreadable length reads as `0`.
#[must_use]
pub fn log_end(log: &File) -> u64 {
    log.metadata().map_or(0, |meta| meta.len())
}

/// What was written to the log at `path` from `from` on, trimmed.
///
/// It is the log's last [`SAID_LIMIT`] bytes at most, from the start of the
/// first whole line among them when that cuts it, with bytes that are not
/// UTF-8 shown as `U+FFFD`. A log that cannot be read said nothing.
#[must_use]
pub fn said_since(path: &Path, from: u64) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let end = log_end(&file);
    let start = from.max(end.saturating_sub(SAID_LIMIT));
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(start)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    let whole_lines = if start > from {
        bytes
            .iter()
            .position(|&b| b == b'\n')
            .map_or(&bytes[..], |newline| &bytes[newline + 1..])
    } else {
        &bytes[..]
    };
    String::from_utf8_lossy(whole_lines).trim().to_owned()
}

#[cfg(test)]
#[path = "detached_tests.rs"]
mod tests;
