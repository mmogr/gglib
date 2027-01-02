//! Copies found on a `PATH` made of temporary directories, and app folders
//! made the same way, so nothing here depends on this machine's own `PATH`
//! or `/Applications`. Only the `read_build` tests run anything, and what
//! they run is the stand-in program (`gglib-test-proc`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::super::copy_version::{Build, build_in, read_build};
use super::{Apps, Search, exe, lines};

/// A temporary directory to build a machine in.
struct Root(tempfile::TempDir);

impl Root {
    fn new() -> Self {
        Self(tempfile::tempdir().expect("a temporary directory"))
    }

    /// `rel` under the root, with its parent directories made.
    fn at(&self, rel: &str) -> PathBuf {
        let path = self.0.path().join(rel);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("its directory");
        path
    }

    /// The directory `rel`, made.
    fn dir(&self, rel: &str) -> PathBuf {
        let path = self.0.path().join(rel);
        std::fs::create_dir_all(&path).expect("a directory");
        path
    }

    /// A file at `rel`, named as a program is on this platform (`.exe` on
    /// Windows), that this user could run: a `gglib` stand-in the [`lines`]
    /// tests list and never start.
    fn gglib(&self, rel: &str) -> PathBuf {
        let named = self.at(rel);
        let name = named.file_name().expect("a name").to_string_lossy();
        Self::program(&named.with_file_name(exe(&name)))
    }

    /// A file at `rel` under exactly that name, that this user could run: the
    /// program inside a macOS bundle, which has no suffix on any platform.
    fn in_bundle(&self, rel: &str) -> PathBuf {
        Self::program(&self.at(rel))
    }

    /// `path`, written as a file this user could run.
    fn program(path: &Path) -> PathBuf {
        let path = path.to_path_buf();
        std::fs::write(&path, b"never run").expect("a file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .expect("its mode");
        }
        path
    }

    /// A `gglib` in the new directory `rel` that follows `instructions`: a
    /// copy the `read_build` tests start.
    fn stand_in(&self, rel: &str, instructions: &str) -> PathBuf {
        gglib_test_proc::install(&self.dir(rel), "gglib", instructions)
    }
}

/// A `PATH` of `dirs`, in order.
fn path_of(dirs: &[&Path]) -> OsString {
    std::env::join_paths(dirs).expect("a PATH")
}

/// A search of `path` with no desktop app locations.
fn search(path: OsString, running: Option<PathBuf>) -> Search {
    Search {
        path,
        running,
        running_build: build("9.9.9 (0123456789ab)"),
        apps: Apps::Bundles(Vec::new()),
    }
}

/// The build `said` names, as a copy prints it after its own name:
/// `0.34.0 (a1b2c3d4e5f6)`, or a version alone.
fn build(said: &str) -> Build {
    build_in(said).expect("a build")
}

/// A build reader that answers from `answers` by path, each answer what that
/// copy prints after its name, and the record of whom it asked.
type Asked = Arc<Mutex<Vec<PathBuf>>>;

fn reader(answers: &[(&Path, &str)]) -> (impl Fn(&Path) -> Option<Build> + use<>, Asked) {
    let asked = Asked::default();
    let record = Arc::clone(&asked);
    let answers: Vec<(PathBuf, String)> = answers
        .iter()
        .map(|(p, v)| (p.to_path_buf(), (*v).to_owned()))
        .collect();
    let read = move |bin: &Path| {
        record.lock().expect("the record").push(bin.to_path_buf());
        answers
            .iter()
            .find(|(p, _)| p == bin)
            .map(|(_, said)| build(said))
    };
    (read, asked)
}

/// The two copies are one version from two commits, as an installed release
/// and a build of `main` are between releases: the commit tells them apart.
#[test]
fn copies_are_listed_in_path_order_and_the_first_is_the_one_gglib_runs() {
    let root = Root::new();
    let (a, b, c) = (root.dir("a"), root.dir("b"), root.dir("c"));
    let first = root.gglib("a/gglib");
    let second = root.gglib("c/gglib");
    let running = root.gglib("build/gglib");
    let (read, _) = reader(&[
        (&first, "0.34.0 (a1b2c3d4e5f6)"),
        (&second, "0.34.0 (0f9e8d7c6b5a)"),
    ]);

    let got = lines(
        &search(path_of(&[&a, &b, &c]), Some(running.clone())),
        &read,
    );

    assert_eq!(
        got,
        vec![
            format!(
                "gglib_on_path_1 = {} (0.34.0, a1b2c3d4e5f6, runs as `gglib`)",
                first.display()
            ),
            format!(
                "gglib_on_path_2 = {} (0.34.0, 0f9e8d7c6b5a, shadowed)",
                second.display()
            ),
            format!("running_from = {}, not on PATH", running.display()),
            "desktop_app = none found".to_owned(),
        ]
    );
}

#[test]
fn the_running_copy_is_this_one_and_is_not_asked() {
    let root = Root::new();
    let (a, b) = (root.dir("a"), root.dir("b"));
    let first = root.gglib("a/gglib");
    let mine = root.gglib("b/gglib");
    let (read, asked) = reader(&[(&first, "0.34.0")]);

    let got = lines(&search(path_of(&[&a, &b]), Some(mine.clone())), &read);

    assert_eq!(
        got[..2],
        [
            format!(
                "gglib_on_path_1 = {} (0.34.0, runs as `gglib`)",
                first.display()
            ),
            format!(
                "gglib_on_path_2 = {} (9.9.9, 0123456789ab, shadowed, this one)",
                mine.display()
            ),
        ]
    );
    assert!(
        !got.iter().any(|line| line.starts_with("running_from")),
        "{got:?}"
    );
    assert_eq!(*asked.lock().expect("the record"), vec![first]);
}

// Unix only: the copy is reached through a link to a file.
#[cfg(unix)]
#[test]
fn a_running_copy_reached_through_a_link_is_this_one() {
    use std::os::unix::fs::symlink;

    let root = Root::new();
    let bin = root.dir("bin");
    let cellar = root.gglib("Cellar/gglib/0.35.0/bin/gglib");
    symlink("../Cellar/gglib/0.35.0/bin/gglib", bin.join("gglib")).expect("a link");
    let (read, _) = reader(&[]);

    let got = lines(&search(path_of(&[&bin]), Some(cellar)), &read);

    assert_eq!(
        got[0],
        format!(
            "gglib_on_path_1 = {} (9.9.9, 0123456789ab, runs as `gglib`, this one)",
            bin.join("gglib").display()
        )
    );
    assert_eq!(got.len(), 2, "{got:?}");
}

/// `a` is on `PATH` twice, and once more through a link to the folder.
#[test]
fn a_repeated_entry_or_a_linked_folder_is_listed_once_under_its_first_path() {
    let root = Root::new();
    let (a, b) = (root.dir("a"), root.dir("b"));
    let first = root.gglib("a/gglib");
    let other = root.gglib("b/gglib");
    let linked = root.0.path().join("a-again");
    gglib_core::paths::link_folder(&a, &linked);
    let (read, asked) = reader(&[(&first, "0.34.0"), (&other, "0.30.0")]);

    let got = lines(&search(path_of(&[&a, &b, &linked, &a, &b]), None), &read);

    assert_eq!(
        got,
        vec![
            format!(
                "gglib_on_path_1 = {} (0.34.0, runs as `gglib`)",
                first.display()
            ),
            format!("gglib_on_path_2 = {} (0.30.0, shadowed)", other.display()),
            "desktop_app = none found".to_owned(),
        ]
    );
    assert_eq!(*asked.lock().expect("the record"), vec![first, other]);
}

/// `c` reaches `a`'s file through a link to the file.
// Unix only: the link is to a file.
#[cfg(unix)]
#[test]
fn a_link_to_a_listed_file_is_listed_once_under_its_first_path() {
    use std::os::unix::fs::symlink;

    let root = Root::new();
    let (a, b, c) = (root.dir("a"), root.dir("b"), root.dir("c"));
    let first = root.gglib("a/gglib");
    symlink(&first, c.join("gglib")).expect("a file link");
    let other = root.gglib("b/gglib");
    let (read, _) = reader(&[(&first, "0.34.0"), (&other, "0.30.0")]);

    let got = lines(&search(path_of(&[&a, &c, &b]), None), &read);

    assert_eq!(
        got,
        vec![
            format!(
                "gglib_on_path_1 = {} (0.34.0, runs as `gglib`)",
                first.display()
            ),
            format!("gglib_on_path_2 = {} (0.30.0, shadowed)", other.display()),
            "desktop_app = none found".to_owned(),
        ]
    );
}

#[test]
fn a_folder_named_as_the_program_is_not_a_copy() {
    let root = Root::new();
    let (a, b) = (root.dir("a"), root.dir("b"));
    root.dir(&format!("a/{}", exe("gglib")));
    let runnable = root.gglib("b/gglib");
    let (read, _) = reader(&[]);

    let got = lines(&search(path_of(&[&a, &b]), None), &read);

    assert_eq!(
        got[0],
        format!(
            "gglib_on_path_1 = {} (version unknown, runs as `gglib`)",
            runnable.display()
        )
    );
    assert_eq!(got.len(), 2, "{got:?}");
}

// Unix only: a file is told from a program by its execute bits.
#[cfg(unix)]
#[test]
fn a_file_with_no_execute_bit_is_not_a_copy() {
    use std::os::unix::fs::PermissionsExt as _;

    let root = Root::new();
    let (a, b) = (root.dir("a"), root.dir("b"));
    let plain = root.gglib("a/gglib");
    std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644)).expect("its mode");
    let runnable = root.gglib("b/gglib");
    let (read, _) = reader(&[]);

    let got = lines(&search(path_of(&[&a, &b]), None), &read);

    assert_eq!(
        got[0],
        format!(
            "gglib_on_path_1 = {} (version unknown, runs as `gglib`)",
            runnable.display()
        )
    );
    assert_eq!(got.len(), 2, "{got:?}");
}

#[test]
fn an_empty_path_finds_nothing_and_says_where_this_one_runs_from() {
    let root = Root::new();
    let running = root.gglib("build/gglib");
    let (read, asked) = reader(&[]);

    let got = lines(&search(OsString::new(), Some(running.clone())), &read);

    assert_eq!(
        got,
        vec![
            "gglib_on_path = none found".to_owned(),
            format!("running_from = {}, not on PATH", running.display()),
            "desktop_app = none found".to_owned(),
        ]
    );
    assert!(asked.lock().expect("the record").is_empty());
}

/// An `Info.plist` for a bundle whose own program is the file `program`.
fn plist(root: &Root, bundle: &str, program: &str) {
    std::fs::write(
        root.at(&format!("{bundle}/Contents/Info.plist")),
        format!(
            "<?xml version=\"1.0\"?>\n<plist version=\"1.0\"><dict>\n\
             <key>CFBundleExecutable</key>\n<string>{program}</string>\n\
             <key>CFBundleName</key>\n<string>gglib</string>\n\
             <key>CFBundleShortVersionString</key>\n  <string>0.35.0</string>\n\
             </dict></plist>\n"
        ),
    )
    .expect("an Info.plist");
}

/// Five bundles: one that carries a `gglib` CLI beside its app, one whose app
/// is itself the file named `gglib`, one with no CLI, one whose CLI does not
/// answer, and an older one whose plist is missing. A sixth name is not
/// installed.
#[test]
fn a_mac_app_reports_the_build_of_the_gglib_inside_and_is_never_run() {
    let root = Root::new();
    plist(&root, "Applications/gglib.app", "gglib-gui");
    let cli = root.in_bundle("Applications/gglib.app/Contents/MacOS/gglib");
    plist(&root, "home/Applications/gglib.app", "gglib");
    let app_itself = root.in_bundle("home/Applications/gglib.app/Contents/MacOS/gglib");
    plist(&root, "opt/gglib.app", "gglib-gui");
    plist(&root, "srv/gglib.app", "gglib-gui");
    let silent = root.in_bundle("srv/gglib.app/Contents/MacOS/gglib");
    root.dir("home/Applications/GGLib GUI.app/Contents");
    let bundles = vec![
        root.0.path().join("Applications/gglib.app"),
        root.0.path().join("Applications/GGLib GUI.app"),
        root.0.path().join("home/Applications/gglib.app"),
        root.0.path().join("opt/gglib.app"),
        root.0.path().join("srv/gglib.app"),
        root.0.path().join("home/Applications/GGLib GUI.app"),
    ];
    let (read, asked) = reader(&[
        (&cli, "0.35.0 (a1b2c3d4e5f6)"),
        (&app_itself, "0.35.0 (ffffffffffff)"),
    ]);
    let mut machine = search(OsString::new(), None);
    machine.apps = Apps::Bundles(bundles.clone());

    let got = lines(&machine, &read);

    assert_eq!(
        got,
        vec![
            "gglib_on_path = none found".to_owned(),
            format!(
                "desktop_app_1 = {} (0.35.0, a1b2c3d4e5f6)",
                bundles[0].display()
            ),
            format!("desktop_app_2 = {} (0.35.0)", bundles[2].display()),
            format!("desktop_app_3 = {} (0.35.0)", bundles[3].display()),
            // Its CLI was asked and gave nothing, so the plist's version stands.
            format!("desktop_app_4 = {} (0.35.0)", bundles[4].display()),
            format!("desktop_app_5 = {} (version unknown)", bundles[5].display()),
        ]
    );
    assert_eq!(
        *asked.lock().expect("the record"),
        vec![cli, silent],
        "only the CLI a bundle carries is run, never its app"
    );
}

/// The `gglib` inside a bundle that is also on `PATH`, as Homebrew links it,
/// is asked once for both of its lines.
#[test]
fn a_bundled_gglib_that_is_also_on_path_is_asked_once() {
    let root = Root::new();
    plist(&root, "Applications/gglib.app", "gglib-gui");
    let cli = root.in_bundle("Applications/gglib.app/Contents/MacOS/gglib");
    let bundle = root.0.path().join("Applications/gglib.app");
    let (read, asked) = reader(&[(&cli, "0.35.0 (a1b2c3d4e5f6)")]);
    let mut machine = search(path_of(&[cli.parent().expect("its folder")]), None);
    machine.apps = Apps::Bundles(vec![bundle.clone()]);

    let got = lines(&machine, &read);

    assert_eq!(
        got.last(),
        Some(&format!(
            "desktop_app_1 = {} (0.35.0, a1b2c3d4e5f6)",
            bundle.display()
        ))
    );
    // On Windows a copy on `PATH` is `gglib.exe`, which the file in a bundle
    // is not, so there the bundle's line is the only one that asks.
    if cfg!(unix) {
        assert_eq!(
            got[0],
            format!(
                "gglib_on_path_1 = {} (0.35.0, a1b2c3d4e5f6, runs as `gglib`)",
                cli.display()
            )
        );
    }
    assert_eq!(*asked.lock().expect("the record"), vec![cli]);
}

#[test]
fn a_linux_app_is_never_run_and_takes_the_version_of_the_gglib_beside_it() {
    let root = Root::new();
    let (usr, old) = (root.dir("usr/bin"), root.dir("opt/bin"));
    let cli = root.gglib("usr/bin/gglib");
    let app = root.gglib("usr/bin/gglib-gui");
    let old_app = root.gglib("opt/bin/gglib-app");
    let (read, asked) = reader(&[(&cli, "0.35.0 (a1b2c3d4e5f6)")]);
    let mut machine = search(path_of(&[&usr, &old]), None);
    machine.apps = Apps::OnPath(super::LINUX_APP_NAMES);

    let got = lines(&machine, &read);

    assert_eq!(
        got,
        vec![
            format!(
                "gglib_on_path_1 = {} (0.35.0, a1b2c3d4e5f6, runs as `gglib`)",
                cli.display()
            ),
            format!("desktop_app_1 = {} (0.35.0, a1b2c3d4e5f6)", app.display()),
            format!("desktop_app_2 = {} (version unknown)", old_app.display()),
        ]
    );
    let asked = asked.lock().expect("the record").clone();
    assert_eq!(asked, vec![cli], "only the CLI is run, and once");
}

#[test]
fn a_windows_install_folder_takes_the_version_of_the_gglib_inside() {
    let root = Root::new();
    let folder = root.dir("Local/gglib-gui");
    let cli = root.gglib("Local/gglib-gui/gglib");
    let (read, _) = reader(&[(&cli, "0.35.0")]);
    let mut machine = search(OsString::new(), None);
    machine.apps = Apps::Folders(vec![folder.clone(), root.0.path().join("missing")]);

    let got = lines(&machine, &read);

    assert_eq!(
        got[1..],
        [format!("desktop_app_1 = {} (0.35.0)", folder.display())]
    );

    // The copy inside is `gglib.exe` there: a `gglib` with no suffix beside
    // the app is not taken for it, and nothing is asked of it.
    if cfg!(windows) {
        let bare = root.dir("Local/bare");
        std::fs::write(bare.join("gglib"), b"never run").expect("a file");
        let (read, asked) = reader(&[]);
        machine.apps = Apps::Folders(vec![bare.clone()]);

        let got = lines(&machine, &read);

        assert_eq!(
            got[1..],
            [format!(
                "desktop_app_1 = {} (version unknown)",
                bare.display()
            )]
        );
        assert!(asked.lock().expect("the record").is_empty());
    }
}

#[test]
fn a_copy_answers_its_build_and_anything_else_reads_as_unknown() {
    let root = Root::new();
    let answers = root.stand_in("ok", "print gglib 0.34.0 (a1b2c3d4e5f6)");
    let fails = root.stand_in("fails", "print gglib 0.34.0\nexit 1");
    let noise = root.stand_in("noise", "print usage: something else");
    let reads = root.stand_in("reads", "read\nprint gglib 0.1.0");
    let wait = Duration::from_secs(5);

    assert_eq!(
        read_build(&answers, wait),
        Some(build("0.34.0 (a1b2c3d4e5f6)"))
    );
    assert_eq!(read_build(&fails, wait), None);
    assert_eq!(read_build(&noise, wait), None);
    // Nothing on stdin: `read` meets the end of input at once. With a stdin
    // left open it would read until the wait was up, and have no build. It
    // prints no commit, as every gglib before 0.2 did, so it has a version
    // alone.
    assert_eq!(
        read_build(&reads, wait),
        Some(Build::of_version("0.1.0".to_owned()))
    );
    assert_eq!(read_build(&root.0.path().join("missing"), wait), None);
}

/// The copy is a wrapper that starts a program and waits for it, as a
/// `.cmd` shim does: killed, it leaves that program running with the
/// output still open, and the wait ends all the same.
#[test]
fn a_copy_that_hangs_is_killed_and_reads_as_unknown() {
    let root = Root::new();
    let sleeps = gglib_test_proc::install(&root.dir("hangs/behind"), "sleeps", "sleep 30");
    let hangs = gglib_test_proc::wrap(&root.dir("hangs"), "gglib", &sleeps);

    let started = Instant::now();
    let got = read_build(&hangs, Duration::from_millis(300));

    assert_eq!(got, None);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "took {:?}",
        started.elapsed()
    );
}
