//! What a `--version` line says of a build, and when two builds differ.
//! Nothing here runs anything: the tests that start a copy are with
//! [`copies`](super::super::copies)'s.

use super::{Build, build_in};

fn build(version: &str, commit: Option<&str>) -> Build {
    Build {
        version: version.to_owned(),
        commit: commit.map(str::to_owned),
    }
}

#[test]
fn a_version_line_gives_the_version_and_the_commit_after_it() {
    assert_eq!(
        build_in("gglib 0.44.0 (b0febaa93f43)"),
        Some(build("0.44.0", Some("b0febaa93f43")))
    );
    // A build made where there was no git, and every gglib from before the
    // commit was printed.
    assert_eq!(build_in("gglib 0.44.0"), Some(build("0.44.0", None)));
    // A candidate's version, and a commit printed in full or abbreviated by
    // git itself.
    assert_eq!(
        build_in("gglib 0.43.1-rc.3 (04b371e5)"),
        Some(build("0.43.1-rc.3", Some("04b371e5")))
    );
    let full = "b0febaa93f4393d71db4a79ba67f9a99ed439030";
    assert_eq!(
        build_in(&format!("gglib 0.44.0 ({full})")),
        Some(build("0.44.0", Some(full)))
    );
    // A commit a packager typed in capitals is the same commit.
    assert_eq!(
        build_in("gglib 0.44.0 (B0FEBAA93F43)"),
        Some(build("0.44.0", Some("b0febaa93f43")))
    );
}

#[test]
fn a_word_after_the_version_that_is_not_a_commit_is_no_commit() {
    for line in [
        "gglib 0.44.0 (unknown)",
        "gglib 0.44.0 (b0feb)",
        "gglib 0.44.0 b0febaa93f43",
        "gglib 0.44.0 (b0febaa93f43",
        "gglib 0.44.0 (b0febaa93f43-dirty)",
        "gglib 0.44.0 built today (b0febaa93f43)",
    ] {
        assert_eq!(build_in(line), Some(build("0.44.0", None)), "{line}");
    }
    assert_eq!(build_in("usage: something else"), None);
    assert_eq!(build_in(""), None);
}

#[test]
fn a_build_is_spelled_as_version_prints_it() {
    assert_eq!(
        build("0.44.0", Some("b0febaa93f43")).to_string(),
        "0.44.0 (b0febaa93f43)"
    );
    assert_eq!(build("0.44.0", None).to_string(), "0.44.0");
    assert_eq!(
        Build::running().to_string(),
        gglib_build_info::LONG_VERSION,
        "the running build reads as `gglib --version` does"
    );
}

#[test]
fn two_builds_differ_by_version_or_by_commit_when_both_name_one() {
    let release = build("0.44.0", Some("b0febaa93f43"));

    assert!(release.differs_from(&build("0.43.0", Some("b0febaa93f43"))));
    assert!(release.differs_from(&build("0.44.0", Some("0f9e8d7c6b5a"))));
    assert!(!release.differs_from(&release));
    // One commit at two widths is one commit.
    assert!(!release.differs_from(&build("0.44.0", Some("b0febaa9"))));
    assert!(!build("0.44.0", Some("b0febaa9")).differs_from(&release));
    // With no commit on either side, one version is taken for one build.
    assert!(!release.differs_from(&build("0.44.0", None)));
    assert!(!build("0.44.0", None).differs_from(&release));
    assert!(build("0.43.0", None).differs_from(&release));
}
