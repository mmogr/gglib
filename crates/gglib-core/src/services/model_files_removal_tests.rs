//! What an update may delete: over real files, the rule's every edge.

use std::path::PathBuf;

use chrono::Utc;

use super::*;
use crate::domain::{ComponentRole, Model, ModelFile, NewModel};

/// The folder a download of `o/r` makes, where the models here are.
const OWN: &str = "o_r";

/// Model `id` of repository `o/r` whose file is `weights` in `folder`, with a
/// record of each of `files`.
fn model(id: i64, folder: &Path, weights: &str, files: &[(&str, ModelFileRole)]) -> LibraryModel {
    let file = crate::paths::canonical(folder).unwrap().join(weights);
    let mut new = NewModel::new(format!("model {id}"), file, None, Utc::now());
    new.hf_repo_id = Some("o/r".to_owned());
    new.variant_label = Some("r".to_owned());
    let records = files
        .iter()
        .zip(0..)
        .map(|((path, role), index)| ModelFile {
            model_id: id,
            file_index: index,
            file_path: (*path).to_owned(),
            role: *role,
            size: 1,
            sha256: "0".repeat(64),
        });
    LibraryModel {
        model: Model::stored(id, &new),
        records: records.collect(),
    }
}

/// A folder holding each of `files`.
fn folder(files: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in files {
        let path = dir.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, file).unwrap();
    }
    dir
}

/// The names `paths` end with.
fn names(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

const WEIGHTS: ModelFileRole = ModelFileRole::Weights;
const PROJECTOR: ModelFileRole = ModelFileRole::Projector;

/// Only the old weights and projector that are on disk and not among the new
/// files are left behind: no component, and no file without a record.
#[test]
fn only_recorded_weights_and_projectors_are_left_behind() {
    let dir = folder(&[
        "o_r/a.gguf",
        "o_r/b.gguf",
        "o_r/mmproj.gguf",
        "o_r/vae.gguf",
        "o_r/mine.gguf",
    ]);
    let old = model(
        1,
        &dir.path().join(OWN),
        "a.gguf",
        &[
            ("a.gguf", WEIGHTS),
            ("b.gguf", WEIGHTS),
            ("gone.gguf", WEIGHTS),
            ("mmproj.gguf", PROJECTOR),
            ("vae.gguf", ModelFileRole::Component(ComponentRole::Vae)),
        ],
    );

    let left = left_behind(&old, &[dir.path().join("o_r/a.gguf")]);

    assert_eq!(names(&left), ["b.gguf", "mmproj.gguf"]);
}

/// A record that leads out of the model's folder names nothing that may be
/// deleted: not by a full path, nor by `..`.
#[test]
fn a_record_that_leads_out_of_the_folder_names_nothing() {
    let dir = folder(&["o_r/a.gguf", "outside.gguf"]);
    let outside = dir.path().join("outside.gguf");
    let old = model(
        1,
        &dir.path().join(OWN),
        "a.gguf",
        &[
            ("a.gguf", WEIGHTS),
            ("../outside.gguf", WEIGHTS),
            (&outside.to_string_lossy(), WEIGHTS),
        ],
    );

    assert_eq!(names(&left_behind(&old, &[])), ["a.gguf"]);
}

/// Nor through a folder that is a link to another.
#[test]
fn a_record_through_a_linked_folder_names_nothing() {
    let dir = folder(&["o_r/a.gguf", "theirs/b.gguf"]);
    crate::paths::link_folder(dir.path().join("theirs"), dir.path().join("o_r/sub"));
    let old = model(
        1,
        &dir.path().join(OWN),
        "a.gguf",
        &[("a.gguf", WEIGHTS), ("sub/b.gguf", WEIGHTS)],
    );

    assert_eq!(names(&left_behind(&old, &[])), ["a.gguf"]);
}

/// A model whose file its owner pointed elsewhere has no folder of its own:
/// a file there with a record's name is not known to be the model's, whether
/// the model's file was renamed or only moved.
#[test]
fn nothing_is_left_behind_beside_a_file_pointed_elsewhere() {
    let projector = ("mmproj.gguf", PROJECTOR);
    let dir = folder(&[
        "o_r/chosen.gguf",
        "o_r/a.gguf",
        "mixed/a.gguf",
        "mixed/mmproj.gguf",
    ]);

    let renamed = model(
        1,
        &dir.path().join(OWN),
        "chosen.gguf",
        &[("a.gguf", WEIGHTS)],
    );
    let moved = model(
        1,
        &dir.path().join("mixed"),
        "a.gguf",
        &[("a.gguf", WEIGHTS), projector],
    );

    assert!(left_behind(&renamed, &[]).is_empty());
    assert!(left_behind(&moved, &[]).is_empty());
}

/// A file any model uses is in use, by its records or its links, under
/// whatever name it reaches it.
#[test]
fn a_file_a_model_uses_is_in_use() {
    let dir = folder(&["a.gguf", "b.gguf", "mmproj.gguf", "free.gguf", "sub/x"]);
    let by_record = model(1, dir.path(), "a.gguf", &[("a.gguf", WEIGHTS)]);
    let mut by_link = model(2, dir.path(), "b.gguf", &[]);
    by_link.model.projector_path = Some(dir.path().join("sub/../mmproj.gguf"));
    let in_use = InUse::of(&[dir.path().join("new.gguf")], &[by_record, by_link]);

    let used = ["a.gguf", "b.gguf", "mmproj.gguf", "free.gguf", "gone.gguf"]
        .map(|name| in_use.has(&dir.path().join(name)));

    assert_eq!(used, [true, true, true, false, false]);
}

/// One file under two names is one file: a hard link stands for a second
/// spelling of the name, as a disk that ignores case has.
#[test]
fn a_file_in_use_under_another_name_is_in_use() {
    let dir = folder(&["zeta.gguf", "Other.gguf"]);
    let second = dir.path().join("second.gguf");
    std::fs::hard_link(dir.path().join("zeta.gguf"), &second).unwrap();
    let by_record = model(1, dir.path(), "zeta.gguf", &[("zeta.gguf", WEIGHTS)]);

    assert!(InUse::of(&[], &[by_record]).has(&second));
    assert!(InUse::of(&[dir.path().join("zeta.gguf")], &[]).has(&second));
    assert!(!InUse::of(&[dir.path().join("Other.gguf")], &[]).has(&second));
}

/// The new spelling of a file's name is not there yet. Where the disk ignores
/// case it opens the old file, which is then in use; on any other disk the old
/// file is one of its own, and is not.
#[test]
fn a_name_not_there_yet_is_the_old_file_only_where_the_disk_says_so() {
    let dir = folder(&["Zeta.gguf"]);
    let (old, new) = (dir.path().join("Zeta.gguf"), dir.path().join("zeta.gguf"));
    let one_file = new.exists();

    assert_eq!(InUse::of(&[new], &[]).has(&old), one_file);
}

/// What a file is cannot be read, so it may be the one in use.
// Unix-only: a file nobody may open is made by its mode.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_told_apart_is_in_use() {
    use std::os::unix::fs::PermissionsExt;
    let dir = folder(&["closed.gguf", "free.gguf"]);
    let closed = dir.path().join("closed.gguf");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&closed).is_ok() {
        return; // The tests run as root, whom no mode stops.
    }

    assert!(InUse::of(&[closed], &[]).has(&dir.path().join("free.gguf")));
}

/// A process killed between two renames left a file as its copy alone: that
/// file is left behind too. The copy of one still in use is in use with it,
/// though the file itself is not there.
#[test]
fn a_file_there_only_as_its_copy_is_left_behind() {
    let dir = folder(&["o_r/a.gguf", "o_r/b.gguf.replaced"]);
    let own = dir.path().join(OWN);
    let files = [("a.gguf", WEIGHTS), ("b.gguf", WEIGHTS)];
    let old = model(1, &own, "a.gguf", &files);
    let other = model(2, &own, "b.gguf", &files[1..]);

    let left = left_behind(&old, &[own.join("a.gguf")]);

    assert_eq!(names(&left), ["b.gguf"]);
    assert!(InUse::of(&[], &[other]).has(&left[0]));
    assert!(!InUse::of(&[own.join("a.gguf")], &[]).has(&left[0]));
}

/// The copy a swap set aside goes with its file, and alone when the file is
/// gone; nothing else does.
#[test]
fn a_file_is_deleted_with_its_copy() {
    let dir = folder(&["a", "a.replaced", "b.replaced", "ab.replaced"]);
    let path = |name: &str| dir.path().join(name);

    assert!(delete_file(&path("a")).unwrap());
    assert!(!delete_file(&path("b")).unwrap());

    assert!(!path("a").exists() && !path("a.replaced").exists());
    assert!(!path("b.replaced").exists());
    assert!(path("ab.replaced").exists());
}

/// The folders a file leaves empty go, up to the models directory, which
/// stays, as does a folder with anything left in it.
#[test]
fn folders_left_empty_go_up_to_the_models_directory() {
    let dir = folder(&["repo/deep/er/a.gguf", "other/b.gguf", "other/c.gguf"]);
    for file in ["repo/deep/er/a.gguf", "other/b.gguf"] {
        let path = dir.path().join(file);
        std::fs::remove_file(&path).unwrap();
        remove_empty_folders(&path, dir.path());
    }

    assert!(dir.path().is_dir());
    assert!(!dir.path().join("repo").exists());
    assert!(dir.path().join("other/c.gguf").exists());

    let outside = folder(&["x/a"]);
    let file = outside.path().join("x/a");
    std::fs::remove_file(&file).unwrap();
    remove_empty_folders(&file, dir.path());
    assert!(outside.path().join("x").is_dir());
}
