//! A swap puts every file in place or leaves every one as it was, over real
//! files: what is on disk after each way it can end.

use std::path::{Path, PathBuf};

use super::*;

/// A folder of one model's files.
struct Folder(tempfile::TempDir);

impl Folder {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let folder = Self(dir);
        for (name, bytes) in files {
            std::fs::write(folder.path(name), bytes).expect("a file");
        }
        folder
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    /// `name`, staged beside its destination.
    fn staged(&self, name: &str) -> LandedFile {
        LandedFile {
            path: self.path(name),
            landed: Landed::Staged(self.path(&format!("{name}.part"))),
        }
    }

    /// Every file here and its bytes, by name.
    fn holds(&self) -> Vec<(String, String)> {
        let mut held: Vec<_> = std::fs::read_dir(self.0.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (name, std::fs::read_to_string(path).unwrap())
            })
            .collect();
        held.sort();
        held
    }
}

/// `files` as [`Folder::holds`] answers them.
fn files(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(name, bytes)| ((*name).to_owned(), (*bytes).to_owned()))
        .collect()
}

/// Two old files and a part for each, and a part of a file there was none
/// of.
fn three_staged() -> (Folder, Vec<LandedFile>) {
    let folder = Folder::new(&[
        ("a", "old a"),
        ("a.part", "new a"),
        ("b", "old b"),
        ("b.part", "new b"),
        ("c.part", "new c"),
    ]);
    let landed = ["a", "b", "c"].map(|name| folder.staged(name)).to_vec();
    (folder, landed)
}

#[test]
fn every_file_is_replaced_and_no_old_copy_is_left() {
    let (folder, landed) = three_staged();

    let swap = Swap::put_in_place(&landed).expect("the swap");
    assert_eq!(
        folder.holds(),
        files(&[
            ("a", "new a"),
            ("a.replaced", "old a"),
            ("b", "new b"),
            ("b.replaced", "old b"),
            ("c", "new c"),
        ]),
        "the old files are beside the new until the model is registered"
    );
    swap.commit();

    assert_eq!(
        folder.holds(),
        files(&[("a", "new a"), ("b", "new b"), ("c", "new c")])
    );
}

/// The registration failed: each old file is back, the file there was none
/// of is gone, and every new file is staged for the next try.
#[test]
fn a_roll_back_leaves_the_folder_as_it_was() {
    let (folder, landed) = three_staged();
    let before = folder.holds();

    let swap = Swap::put_in_place(&landed).expect("the swap");

    assert_eq!(swap.roll_back(), "");
    assert_eq!(folder.holds(), before);
}

/// The last file cannot be renamed in, its part being gone: the two before
/// it are put back and the error names it.
#[test]
fn a_rename_that_fails_puts_back_the_files_before_it() {
    let (folder, landed) = three_staged();
    std::fs::remove_file(folder.path("c.part")).unwrap();
    let before = folder.holds();

    let failed = Swap::put_in_place(&landed).expect_err("a part is gone");

    let said = failed.to_string();
    assert!(
        said.contains(&format!(
            "{} could not be put in place",
            folder.path("c").display()
        )),
        "{said}"
    );
    assert!(!said.contains("could not be put back"), "{said}");
    assert_eq!(folder.holds(), before);
}

/// The file whose rename failed had an old copy, set aside already: it is
/// whole at its place, and no copy is left.
#[test]
fn a_file_set_aside_and_not_replaced_is_left_whole() {
    let (folder, landed) = three_staged();
    std::fs::remove_file(folder.path("b.part")).unwrap();
    let before = folder.holds();

    Swap::put_in_place(&landed).expect_err("a part is gone");

    assert_eq!(folder.holds(), before);
}

/// Something that is no file is at a destination: it can be neither replaced
/// nor lost.
#[test]
fn a_folder_at_a_destination_stops_the_swap_and_stays() {
    let (folder, landed) = three_staged();
    std::fs::remove_file(folder.path("b")).unwrap();
    std::fs::create_dir(folder.path("b")).unwrap();
    std::fs::write(folder.path("b").join("inside"), "kept").unwrap();

    Swap::put_in_place(&landed).expect_err("a folder is in the way");

    assert_eq!(std::fs::read_to_string(folder.path("a")).unwrap(), "old a");
    assert_eq!(
        std::fs::read_to_string(folder.path("b").join("inside")).unwrap(),
        "kept"
    );
    assert!(!folder.path("a.replaced").exists());
    assert!(!folder.path("b.replaced").exists());
}

/// An earlier swap was killed after it renamed `a` in and before it did
/// `b`. `a` is in place by its bytes now and `b` is swapped: both old copies
/// go once the model is registered, and not before.
#[test]
fn what_a_killed_swap_left_is_cleared_by_the_next() {
    let folder = Folder::new(&[
        ("a", "new a"),
        ("a.replaced", "old a"),
        ("b", "old b"),
        ("b.replaced", "old b"),
        ("b.part", "new b"),
    ]);
    let landed = [
        LandedFile {
            path: folder.path("a"),
            landed: Landed::Adopted(Seen::at(&folder.path("a"))),
        },
        folder.staged("b"),
    ];

    let swap = Swap::put_in_place(&landed).expect("the swap");
    assert!(folder.path("a.replaced").exists());
    swap.commit();

    assert_eq!(folder.holds(), files(&[("a", "new a"), ("b", "new b")]));
}

/// A kill where an old file is renamed aside, there being no links, leaves
/// its copy alone. A swap that fails over it puts it back.
#[test]
fn an_old_file_left_only_as_its_copy_is_put_back_by_a_roll_back() {
    let folder = Folder::new(&[("a.replaced", "old a"), ("a.part", "new a")]);
    let landed = [folder.staged("a")];

    let swap = Swap::put_in_place(&landed).expect("the swap");
    assert_eq!(swap.roll_back(), "");

    assert_eq!(
        folder.holds(),
        files(&[("a", "old a"), ("a.part", "new a")])
    );
}

/// A link at a destination is replaced itself: the file it leads to is
/// another's, and is not touched.
// Unix-only: on Windows a link to a file needs a privilege a test has not.
#[cfg(unix)]
#[test]
fn a_link_is_replaced_and_what_it_leads_to_is_not() {
    let elsewhere = Folder::new(&[("theirs", "theirs")]);
    let folder = Folder::new(&[("a.part", "new a")]);
    std::os::unix::fs::symlink(elsewhere.path("theirs"), folder.path("a")).unwrap();
    let landed = [folder.staged("a")];

    let swap = Swap::put_in_place(&landed).expect("the swap");
    assert_eq!(swap.roll_back(), "");
    assert!(
        std::fs::symlink_metadata(folder.path("a"))
            .unwrap()
            .is_symlink(),
        "the link itself is back"
    );

    Swap::put_in_place(&landed).expect("the swap").commit();
    assert_eq!(folder.holds(), files(&[("a", "new a")]));
    assert_eq!(elsewhere.holds(), files(&[("theirs", "theirs")]));
}

/// `name` in `dir`, as the copies of a swap are named.
#[test]
fn an_old_copy_is_named_for_its_file() {
    assert_eq!(
        set_aside_copy(Path::new("/m/o_r/X.gguf")),
        Path::new("/m/o_r/X.gguf.replaced")
    );
}
