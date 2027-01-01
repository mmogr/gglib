//! The copy a command is handed to and the refusal, over a `PATH` of
//! temporary directories and answers the test gives, so nothing here runs
//! anything or reads this machine's `PATH`.

use std::path::{Path, PathBuf};

use gglib_db::{NewerLibrary, SCHEMA_GENERATION};

use super::{Machine, Other, handed, refusal, refused};
use crate::handlers::config::copies::{Apps, Search};
use crate::handlers::config::copy_version::Build;

/// A `gglib` in `dir/name`, which is made.
fn copy(dir: &Path, name: &str) -> PathBuf {
    let folder = dir.join(name);
    std::fs::create_dir_all(&folder).expect("its directory");
    let path = folder.join(format!("gglib{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&path, "never run").expect("a stand-in");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("its mode");
    }
    path
}

/// A search of the folders `on_path` are in, run from `running`.
fn search(on_path: &[&Path], running: &Path) -> Search {
    let dirs = on_path.iter().map(|bin| bin.parent().expect("a folder"));
    Search {
        path: std::env::join_paths(dirs).expect("a PATH"),
        running: Some(running.to_path_buf()),
        running_build: Build::of_version("9.9.9".to_owned()),
        apps: Apps::Bundles(Vec::new()),
    }
}

/// The build every other copy here says it is.
fn build() -> Build {
    Build {
        version: "1.2.3".to_owned(),
        commit: Some("a1b2c3d4e5f6".to_owned()),
    }
}

/// Another copy at `path` that opens `opens`.
fn other(path: &str, opens: Option<i64>) -> Other {
    Other {
        path: PathBuf::from(path),
        build: Some(build()),
        opens,
    }
}

/// A machine whose running copy is on `PATH` or not, with `others`.
fn machine(on_path: bool, others: Vec<Other>) -> Machine {
    Machine {
        running: "/old/gglib".to_owned(),
        on_path,
        others,
    }
}

fn newer(found: i64) -> NewerLibrary {
    NewerLibrary { found }
}

#[test]
fn the_other_copies_are_asked_and_the_running_one_is_not() {
    let root = tempfile::tempdir().expect("a directory");
    let (mine, old, new) = (
        copy(root.path(), "a"),
        copy(root.path(), "b"),
        copy(root.path(), "c"),
    );
    let silent = copy(root.path(), "d");
    let version = |bin: &Path| (bin != silent).then(build);
    let generation = |bin: &Path, version: &str| {
        assert_eq!(version, "1.2.3", "the generation goes by the version alone");
        assert_ne!(bin, silent, "a copy with no build is not asked");
        Some(if bin == old { 10 } else { 12 })
    };

    let got = Machine::of(
        &search(&[&mine, &old, &new, &silent], &mine),
        &version,
        &generation,
    );

    assert!(got.on_path);
    assert_eq!(got.running, mine.display().to_string());
    let seen: Vec<_> = got.others.iter().map(|o| (&o.path, o.opens)).collect();
    assert_eq!(
        seen,
        [(&old, Some(10)), (&new, Some(12)), (&silent, None)],
        "every other copy, in PATH order"
    );
}

#[test]
fn a_build_run_from_its_folder_is_not_on_path() {
    let root = tempfile::tempdir().expect("a directory");
    let (installed, built) = (copy(root.path(), "bin"), copy(root.path(), "target"));

    let got = Machine::of(&search(&[&installed], &built), &|_| None, &|_, _| None);

    assert!(!got.on_path);
    assert_eq!(got.others.len(), 1);
}

/// A copy opens exactly one generation: the first on `PATH` that opens the
/// library's is chosen, and one that opens a newer or older one never is.
#[test]
fn the_copy_chosen_opens_exactly_the_librarys_generation() {
    let got = machine(
        true,
        vec![
            other("/unknown", None),
            other("/older", Some(10)),
            other("/newest", Some(13)),
            other("/exact", Some(11)),
            other("/exact-later", Some(11)),
        ],
    );

    assert_eq!(got.opener(11).map(|o| &o.path), Some(&"/exact".into()));
    assert_eq!(got.opener(13).map(|o| &o.path), Some(&"/newest".into()));
    assert_eq!(got.opener(12), None, "13 does not open 12");
    assert_eq!(got.opener(14), None);
}

/// A generation newer than this build's.
const NEWER: i64 = SCHEMA_GENERATION + 1;

#[test]
fn a_refusal_names_the_copy_that_opens_the_library() {
    let got = machine(true, vec![other("/new/gglib", Some(NEWER))]);

    let said = refusal(&newer(NEWER), &got, got.opener(NEWER));

    assert!(
        said.starts_with(&format!(
            "this gglib, {} at /old/gglib, is too old for your library",
            gglib_build_info::LONG_VERSION
        )),
        "{said}"
    );
    assert!(
        said.contains(&format!(
            "generation {NEWER}; this build knows {SCHEMA_GENERATION}"
        )),
        "{said}"
    );
    assert!(
        said.contains("gglib 1.2.3 (a1b2c3d4e5f6) at /new/gglib opens it: run that one"),
        "{said}"
    );
    assert!(!said.contains("GGLIB_DATA_DIR"), "{said}");
}

#[test]
fn a_refusal_with_no_copy_to_run_says_so() {
    let got = machine(true, vec![other("/as-old/gglib", Some(10))]);

    let said = refusal(&newer(NEWER), &got, got.opener(NEWER));

    assert!(said.contains("No other gglib on PATH opens it"), "{said}");
}

#[test]
fn a_copy_that_did_not_say_what_it_opens_is_named() {
    let got = machine(true, vec![other("/slow/gglib", None)]);

    let said = refusal(&newer(NEWER), &got, got.opener(NEWER));

    assert!(
        said.contains("gglib 1.2.3 (a1b2c3d4e5f6) at /slow/gglib did not say what it opens"),
        "{said}"
    );
}

/// A copy that gave no build, and one from before `--version` printed a
/// commit, are named by what they did give.
#[test]
fn a_copy_with_no_build_or_no_commit_is_still_named() {
    let silent = Other {
        path: PathBuf::from("/mute/gglib"),
        build: None,
        opens: None,
    };
    let early = Other {
        path: PathBuf::from("/early/gglib"),
        build: Some(Build::of_version("0.30.0".to_owned())),
        opens: None,
    };
    let got = machine(true, vec![silent, early]);

    let said = refusal(&newer(NEWER), &got, got.opener(NEWER));

    assert!(
        said.contains(
            "gglib at /mute/gglib (version unknown), gglib 0.30.0 at /early/gglib \
             did not say what it opens"
        ),
        "{said}"
    );
}

/// The line said at a hand-over names both copies by their build, so two of
/// one version read apart.
#[test]
fn the_hand_over_line_names_both_copies_by_their_build() {
    let got = machine(true, vec![other("/new/gglib", Some(NEWER))]);

    let said = handed(&got, &got.others[0]);

    assert_eq!(
        said,
        format!(
            "gglib {} at /old/gglib is too old for your library, so gglib 1.2.3 \
             (a1b2c3d4e5f6) at /new/gglib is running this command. Update or remove the \
             old one.",
            gglib_build_info::LONG_VERSION
        )
    );
}

#[test]
fn any_other_error_is_returned_as_it_is() {
    let error = anyhow::anyhow!("the disk is full");

    let got = refused(error, &crate::commands::Commands::Gui);

    assert_eq!(got.to_string(), "the disk is full");
}

#[test]
fn a_build_off_path_is_told_how_to_keep_a_library_of_its_own() {
    let got = machine(false, vec![other("/new/gglib", Some(NEWER))]);

    let said = refusal(&newer(NEWER), &got, got.opener(NEWER));

    assert!(
        said.contains("gglib 1.2.3 (a1b2c3d4e5f6) at /new/gglib opens it"),
        "{said}"
    );
    assert!(
        said.contains("GGLIB_DATA_DIR and GGLIB_DAEMON_PORT"),
        "{said}"
    );
}

/// An older library is refused in its own words, and handed to no copy.
#[test]
fn an_older_library_is_refused_as_it_is() {
    let older = gglib_db::OlderLibrary {
        found: SCHEMA_GENERATION - 1,
        db_path: PathBuf::from("/data/gglib.db"),
    };
    let said = older.to_string();

    let got = refused(older.into(), &crate::commands::Commands::Gui);

    assert_eq!(got.to_string(), said);
    assert!(got.downcast_ref::<gglib_db::OlderLibrary>().is_some());
}
