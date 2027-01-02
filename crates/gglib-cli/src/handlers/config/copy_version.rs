//! Another gglib's build, from its `--version`, for
//! [`copies`](super::copies).
//!
//! Every release, from 0.1.0 on, parses its command line before it opens
//! its library or starts anything, so clap answers `--version` first and
//! asking is safe. A copy that hangs is
//! killed when its wait is up; one that fails, or prints something that is
//! not a version, has none.
//!
//! A version alone does not say which build a copy is: `main` carries the
//! last released version until the next release, so a build from a checkout
//! and an installed release can read the same. The commit beside it does.

use gglib_core::utils::process::bounded::run_bounded;
use gglib_core::utils::process::cmd;
use std::fmt;
use std::path::Path;
use std::time::Duration;

/// How long another copy has to answer `--version`.
pub(crate) const VERSION_WAIT: Duration = Duration::from_secs(2);

/// Which gglib a copy is: its version, and the commit it was built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Build {
    /// Its version, such as `0.44.0`.
    pub(crate) version: String,
    /// The commit it was built from. A copy built where there was no git,
    /// and one from before `--version` printed a commit, has none.
    pub(crate) commit: Option<String>,
}

impl Build {
    /// The build that is running.
    pub(crate) fn running() -> Self {
        Self {
            version: gglib_build_info::SEMVER.to_owned(),
            commit: gglib_build_info::HAS_GIT_SHA.then(|| gglib_build_info::GIT_SHA.to_owned()),
        }
    }

    /// A version with no commit, which is all a macOS bundle's `Info.plist`
    /// gives.
    pub(crate) const fn of_version(version: String) -> Self {
        Self {
            version,
            commit: None,
        }
    }

    /// Whether this and `other` are known to be two builds: another version,
    /// or one version from two commits. Where either names no commit, one
    /// version is taken for one build. Two commits are one when either begins
    /// the other, since not every gglib abbreviated its commit to one width.
    pub(crate) fn differs_from(&self, other: &Self) -> bool {
        let two_commits = match (&self.commit, &other.commit) {
            (Some(mine), Some(theirs)) => {
                !mine.starts_with(theirs.as_str()) && !theirs.starts_with(mine.as_str())
            }
            _ => false,
        };
        self.version != other.version || two_commits
    }
}

/// As `gglib --version` spells it: `0.44.0 (a1b2c3d4e5f6)`, or the version
/// alone for a build with no commit.
impl fmt::Display for Build {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.commit {
            Some(commit) => write!(f, "{} ({commit})", self.version),
            None => f.write_str(&self.version),
        }
    }
}

/// Run `bin --version`, with nothing on stdin, and give it `wait` to answer.
/// A copy that does not start, exits with an error, says nothing that reads
/// as a version, or is still running when `wait` is up (it is then killed)
/// has no build.
pub(crate) fn read_build(bin: &Path, wait: Duration) -> Option<Build> {
    let output = run_bounded(cmd(bin).arg("--version"), wait).ok()?;
    if !output.status.success() {
        return None;
    }
    build_in(String::from_utf8_lossy(&output.stdout).lines().next()?)
}

/// The build in a line such as `gglib 0.35.0 (a1b2c3d4e5f6)`: its version,
/// and the commit if the word after the version is one in parentheses.
pub(super) fn build_in(line: &str) -> Option<Build> {
    let mut words = line
        .split_whitespace()
        .skip_while(|word| !word.starts_with(|c: char| c.is_ascii_digit()));
    let version = version_word(words.next()?)?;
    let commit = words.next().and_then(commit_word);
    Some(Build { version, commit })
}

/// The commit in `(a1b2c3d4e5f6)`: hex digits in parentheses, from the seven
/// the first releases printed to the forty of a commit in full. It is given
/// in lower case, as git prints it, so one commit compares equal however a
/// packager typed it.
fn commit_word(word: &str) -> Option<String> {
    let hex = word.strip_prefix('(')?.strip_suffix(')')?;
    let is_commit = (7..=40).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit());
    is_commit.then(|| hex.to_ascii_lowercase())
}

/// The version in a line such as `gglib 0.35.0 (a1b2c3d4e5f6)`: its first
/// word that starts with a digit, if that word is short and plain.
pub(super) fn version_word(line: &str) -> Option<String> {
    let word = line
        .split_whitespace()
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))?;
    let plain = word.len() <= 40
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'));
    plain.then(|| word.to_owned())
}

#[cfg(test)]
#[path = "copy_version_tests.rs"]
mod tests;
