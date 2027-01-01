//! What the CLI does about a library a newer gglib made.
//!
//! Every gglib on a machine shares one library, and each opens exactly one
//! schema generation: a copy refuses a library of any other. A developer with
//! a packaged install and a build from a checkout meets this when `gglib` on
//! `PATH` is older than the library.
//!
//! So a copy that is refused a newer library looks at the other copies on
//! `PATH` ([`copies`]) and asks each which generation it opens
//! ([`copy_generation`]). If one opens exactly the library's, and the copy
//! that was run is itself on `PATH`, the command line is handed to that one
//! and a line on stderr says so. Of several, the first on `PATH` is chosen.
//!
//! Nothing is handed over:
//!
//! - from a binary that is not on `PATH`, which is a build run from its own
//!   folder: its developer asked for that build, and is told how to give it
//!   a library of its own;
//! - from `daemon run`, which the CLI and the desktop app start and nobody
//!   types;
//! - by a copy that was itself handed the command ([`HANDED_OVER`]), so a
//!   wrapper named `gglib` cannot make a loop;
//! - on Windows, where a program started through
//!   `gglib_core::utils::process` gets a console of its own.
//!
//! Each of those is refused in a sentence that names the copy to run. A
//! library an older gglib made is refused as it is, in the words of
//! `gglib_db::OlderLibrary`, and handed to no copy.

use std::path::{Path, PathBuf};

use gglib_db::{NewerLibrary, SCHEMA_GENERATION};

use crate::commands::Commands;
use crate::handlers::config::{copies, copy_generation, copy_version};
use crate::subcommands::DaemonCommand;

/// Set for a copy that is handed a command, which then never hands it on.
pub const HANDED_OVER: &str = "GGLIB_HANDED_OVER";

/// Another `gglib` on `PATH`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Other {
    /// Where it is on `PATH`.
    pub(crate) path: PathBuf,
    /// Which build it is, if it said.
    pub(crate) build: Option<copy_version::Build>,
    /// The library generation it opens, if that could be learned.
    pub(crate) opens: Option<i64>,
}

impl Other {
    /// `gglib <build> at <path>`, the build as `--version` spells it, so two
    /// copies of one version read apart.
    fn named(&self) -> String {
        let path = self.path.display();
        self.build.as_ref().map_or_else(
            || format!("gglib at {path} (version unknown)"),
            |build| format!("gglib {build} at {path}"),
        )
    }
}

/// The copies of gglib on this machine's `PATH`, seen from the running one.
pub(crate) struct Machine {
    /// The running binary, as it is shown.
    pub(crate) running: String,
    /// Whether the running binary is one of the copies on `PATH`.
    pub(crate) on_path: bool,
    /// Every other copy on `PATH`, in its order.
    pub(crate) others: Vec<Other>,
}

impl Machine {
    /// This machine, with each other copy asked its build and its
    /// generation.
    fn here() -> Self {
        Self::of(
            &copies::Search::here(),
            &|bin| copy_version::read_build(bin, copy_version::VERSION_WAIT),
            &|bin, version| {
                copy_generation::read_generation(bin, version, copy_generation::GENERATION_WAIT)
            },
        )
    }

    /// What `search` finds, with `build_of` and `generation_of` asked of
    /// each other copy. A copy that gave no build is not asked its
    /// generation, which goes by the version.
    pub(crate) fn of(
        search: &copies::Search,
        build_of: &dyn Fn(&Path) -> Option<copy_version::Build>,
        generation_of: &dyn Fn(&Path, &str) -> Option<i64>,
    ) -> Self {
        let (on_path, paths) = copies::others_on_path(search);
        let others = paths
            .into_iter()
            .map(|path| {
                let build = build_of(&path);
                let opens = build
                    .as_ref()
                    .and_then(|build| generation_of(&path, &build.version));
                Other { path, build, opens }
            })
            .collect();
        let running = search.running.as_ref().map_or_else(
            || "gglib".to_owned(),
            |running| running.display().to_string(),
        );
        Self {
            running,
            on_path,
            others,
        }
    }

    /// The copy to run for a library of generation `found`: the first on
    /// `PATH` that opens exactly that generation.
    pub(crate) fn opener(&self, found: i64) -> Option<&Other> {
        self.others.iter().find(|other| other.opens == Some(found))
    }
}

/// What `main` returns for `error`, which opening the library gave, with
/// `command` the command that needed it.
///
/// Any error but [`NewerLibrary`] is returned as it is. For that one, the
/// command line is handed to a copy on `PATH` that opens the library, and
/// this does not return; where it is not handed over (the module says
/// when), the error says which copy to run, or that there is none.
#[must_use]
pub fn refused(error: anyhow::Error, command: &Commands) -> anyhow::Error {
    let Some(newer) = error.downcast_ref::<NewerLibrary>() else {
        return error;
    };
    let machine = Machine::here();
    let opener = machine.opener(newer.found);
    if let Some(other) = opener
        && machine.on_path
        && hands_over(command)
    {
        eprintln!("{}", handed(&machine, other));
        let failed = run_instead(&other.path);
        eprintln!("{} could not be run: {failed}", other.path.display());
    }
    anyhow::anyhow!(refusal(newer, &machine, opener))
}

/// Whether this process may hand `command` to another copy at all.
fn hands_over(command: &Commands) -> bool {
    let service = matches!(
        command,
        Commands::Daemon {
            command: DaemonCommand::Run { .. }
        }
    );
    cfg!(unix) && !service && std::env::var_os(HANDED_OVER).is_none()
}

/// The line said before `other` takes the command over.
fn handed(machine: &Machine, other: &Other) -> String {
    format!(
        "gglib {} at {} is too old for your library, so {} is running this command. \
         Update or remove the old one.",
        gglib_build_info::LONG_VERSION,
        machine.running,
        other.named()
    )
}

/// The refusal of a library `newer` describes, on `machine`, where `opener`
/// is the copy that opens it, if there is one.
pub(crate) fn refusal(newer: &NewerLibrary, machine: &Machine, opener: Option<&Other>) -> String {
    let mut said = format!(
        "this gglib, {} at {}, is too old for your library, which a newer gglib made \
         (schema generation {}; this build knows {SCHEMA_GENERATION}).",
        gglib_build_info::LONG_VERSION,
        machine.running,
        newer.found
    );
    said.push_str(&opener.map_or_else(
        || none_opens(&machine.others),
        |other| {
            format!(
                " {} opens it: run that one, and update or remove this one.",
                other.named()
            )
        },
    ));
    if !machine.on_path {
        said.push_str(
            " To keep a development build's library apart from your installed one, set \
             GGLIB_DATA_DIR and GGLIB_DAEMON_PORT for it.",
        );
    }
    said
}

/// The sentence for a library no copy in `others` is known to open, which
/// names each that did not say what it opens: it may open it.
fn none_opens(others: &[Other]) -> String {
    let silent: Vec<String> = others
        .iter()
        .filter(|other| other.opens.is_none())
        .map(Other::named)
        .collect();
    if silent.is_empty() {
        " No other gglib on PATH opens it. Update this one.".to_owned()
    } else {
        format!(
            " No other gglib on PATH is known to open it; {} did not say what it opens. \
             Update this one.",
            silent.join(", ")
        )
    }
}

/// Run `bin` with this process's arguments in its place. It returns only
/// when `bin` could not be started, with why.
#[cfg(unix)]
fn run_instead(bin: &Path) -> std::io::Error {
    use std::os::unix::process::CommandExt as _;
    gglib_core::utils::process::cmd(bin)
        .args(std::env::args_os().skip(1))
        .env(HANDED_OVER, "1")
        .exec()
}

/// Nothing is handed over on Windows ([`hands_over`]).
#[cfg(not(unix))]
fn run_instead(_bin: &Path) -> std::io::Error {
    std::io::Error::from(std::io::ErrorKind::Unsupported)
}

#[cfg(test)]
#[path = "hand_over_tests.rs"]
mod tests;
