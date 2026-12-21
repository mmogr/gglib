//! Which model a download is of, and which variant a model is: through the
//! manager, over a library and real files.

use super::super::machine_tests::{Disk, Machine, REPO, completed};
use super::super::*;

const LONE: (&str, &str) = ("zeta-Q8_0.gguf", "weights eight");
const FOUR: (&str, &str) = ("zeta-Q4_K_M.gguf", "weights four");

/// A library holding [`LONE`], downloaded while it was the repository's one
/// file, its owner's name and tag on it.
async fn lone_model() -> Disk {
    let disk = Disk::new();
    let machine = Machine::new(&disk, &[LONE]).await;
    completed(machine.download("zeta-Q8_0").await);
    disk.edit(1, |model| {
        model.name = "mine".to_owned();
        model.tags = vec!["my-tag".to_owned()];
    })
    .await;
    disk
}

/// The one model is still row 1, with its owner's name and tag, and is
/// labelled `label`.
fn still_the_one(disk: &Disk, label: &str) {
    let models = disk.library.models();
    assert_eq!(models.len(), 1, "{models:?}");
    assert_eq!((models[0].id, models[0].name.as_str()), (1, "mine"));
    assert_eq!(models[0].tags, ["my-tag"]);
    assert_eq!(models[0].variant_label.as_deref(), Some(label));
}

/// The uploader added a second size, so the same file is labelled `Q8_0`
/// now. An update and a repeat download each find the model by its file,
/// fetch nothing, and leave one row with its name and tags.
#[tokio::test]
async fn a_model_whose_label_changed_is_one_model_still() {
    for by_label in [false, true] {
        let disk = lone_model().await;
        let machine = Machine::new(&disk, &[LONE, FOUR]).await;

        let ended = if by_label {
            machine.download("Q8_0").await
        } else {
            machine.upgrade(1).await
        };

        assert_eq!(
            completed(ended),
            "Nothing to download: every file is as it should be"
        );
        assert_eq!(machine.fetched(), Vec::<String>::new());
        still_the_one(&disk, "Q8_0");
    }
}

/// The model's file and label are both gone, and another variant's label
/// holds the model's as a token: that one is not the model's, so nothing is
/// queued, fetched or deleted.
#[tokio::test]
async fn a_variant_that_only_looks_like_the_models_is_refused() {
    let disk = Disk::new();
    let eight = ("zeta-Q8_0.gguf", "weights");
    let machine = Machine::new(&disk, &[FOUR, eight]).await;
    completed(machine.download("Q4_K_M").await);
    let before = disk.files();

    let machine = Machine::new(&disk, &[("zeta-UD-Q4_K_M.gguf", "weights ud"), eight]).await;
    let refused = machine.try_upgrade(1).await;

    let Err(DownloadError::NotFound { message }) = &refused else {
        panic!("not found: {refused:?}");
    };
    assert!(message.contains("'Q4_K_M' any more"), "{message}");
    assert_eq!(machine.fetched(), Vec::<String>::new());
    assert_eq!(disk.files(), before);
}

/// `zeta.gguf` beside a split `zeta` in one repository: two models, each
/// with its own files, through a download and an update of each.
#[tokio::test]
async fn a_file_and_a_split_of_its_name_stay_two_models() {
    let disk = Disk::new();
    let files = [
        ("zeta.gguf", "weights whole"),
        ("zeta-00001-of-00002.gguf", "weights 1"),
        ("zeta-00002-of-00002.gguf", "weights 2"),
    ];
    let machine = Machine::new(&disk, &files).await;
    let labels: Vec<String> = machine.hub.repos[0]
        .variants()
        .into_iter()
        .map(|variant| variant.label)
        .collect();
    assert_eq!(labels.len(), 2);

    for label in &labels {
        completed(machine.download(label).await);
    }
    for id in [1, 2] {
        completed(machine.upgrade(id).await);
    }

    assert_eq!(disk.library.models().len(), 2);
    assert_eq!(disk.files().len(), 3, "{:?}", disk.files());
    assert_eq!(disk.records(1).len() + disk.records(2).len(), 3);
}

/// The uploader moved the file, so its label names a file the library has
/// not: a plain download of the label adds a model, and the first keeps its
/// row, its records and its file. An update of the first would now give two
/// models the same files, and is refused before anything is fetched.
#[tokio::test]
async fn a_label_that_names_another_file_now_does_not_move_the_model() {
    let disk = Disk::new();
    let machine = Machine::new(&disk, &[LONE, FOUR]).await;
    completed(machine.download("Q8_0").await);
    let records = disk.records(1);

    let moved = ("new/zeta-Q8_0.gguf", "weights moved");
    let machine = Machine::new(&disk, &[moved, FOUR]).await;
    completed(machine.download("Q8_0").await);

    assert_eq!(disk.library.models().len(), 2);
    assert_eq!(disk.records(1), records);
    assert_eq!(disk.read(LONE.0).as_deref(), Some(LONE.1));
    assert_eq!(disk.read(moved.0).as_deref(), Some(moved.1));
    machine.fetched();

    disk.edit(2, |model| model.name = "second".to_owned()).await;
    let refused = machine.try_upgrade(1).await;
    let Err(DownloadError::Conflict { message }) = &refused else {
        panic!("a conflict: {refused:?}");
    };
    assert!(message.contains("'second' (ID 2)"), "{message}");
    assert!(message.contains("Remove one of the two"), "{message}");
    assert_eq!(machine.fetched(), Vec::<String>::new());
    assert_eq!(disk.read(LONE.0).as_deref(), Some(LONE.1));
}

/// An update of a model whose file was moved finds it by its label, brings
/// the file from where it is now, and deletes the old one with the folder
/// that empties.
#[tokio::test]
async fn an_update_follows_a_file_that_was_moved() {
    let disk = Disk::new();
    let old = ("old/zeta-Q8_0.gguf", "weights eight");
    let machine = Machine::new(&disk, &[old, FOUR]).await;
    completed(machine.download("Q8_0").await);

    let moved = ("new/zeta-Q8_0.gguf", "weights moved");
    let machine = Machine::new(&disk, &[moved, FOUR]).await;
    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, "1 file downloaded, 1 removed");
    assert_eq!(disk.files(), ["owner_zeta-GGUF/new/zeta-Q8_0.gguf"]);
    assert!(!disk.path("old").exists(), "the emptied folder goes");
    assert_eq!(disk.library.models().len(), 1);
    assert_eq!(disk.records(1)[0].0, moved.0);
}

/// Two models split otherwise are the same weights to a repository that
/// split them a third way: neither is taken for the download, which adds a
/// model and deletes nothing.
#[tokio::test]
async fn a_download_two_models_could_be_is_neither() {
    let disk = Disk::new();
    let lone = ("zeta.gguf", "weights whole");
    let split = ("zeta-00001-of-00001.gguf", "weights one");
    let machine = Machine::new(&disk, &[lone, split]).await;
    for variant in machine.hub.repos[0].variants() {
        completed(machine.download(&variant.label).await);
    }

    let again = [
        ("zeta-00001-of-00002.gguf", "weights 1"),
        ("zeta-00002-of-00002.gguf", "weights 2"),
    ];
    let machine = Machine::new(&disk, &again).await;
    completed(machine.download("zeta").await);

    assert_eq!(disk.library.models().len(), 3);
    assert_eq!(disk.files().len(), 4, "{:?}", disk.files());
}

/// One that did not come from the Hub has nothing to be brought up to, one
/// that is not there cannot be, and one whose download is waiting already
/// is refused rather than lost to it.
#[tokio::test]
async fn what_cannot_be_updated_is_refused_by_its_own_error() {
    let disk = lone_model().await;
    let machine = Machine::new(&disk, &[LONE]).await;
    machine.queue("zeta-Q8_0").await;

    assert!(matches!(
        machine.manager.queue_upgrade_download(1).await,
        Err(DownloadError::AlreadyQueued { .. })
    ));
    assert!(matches!(
        machine.manager.queue_upgrade_download(9).await,
        Err(DownloadError::NotFound { .. })
    ));
    disk.edit(1, |model| model.hf_repo_id = None).await;
    let local = machine.manager.queue_upgrade_download(1).await;
    assert!(
        matches!(&local, Err(DownloadError::Conflict { message })
            if message.starts_with("'mine' did not come from HuggingFace")),
        "{local:?}"
    );
}

/// The repository is asked what it holds once for an update, and no head is
/// read while it has the projector the model's record names.
#[tokio::test]
async fn an_update_asks_the_hub_for_the_repository_once() {
    let disk = Disk::new();
    let files = [LONE, ("mmproj-F16.gguf", "projector")];
    let machine = Machine::new(&disk, &files).await;
    completed(machine.download("zeta-Q8_0").await);

    let machine = Machine::new(&disk, &files).await;
    completed(machine.upgrade(1).await);

    assert_eq!(machine.hub.snapshots_of(REPO), 1);
    assert!(machine.hub.heads_asked.lock().unwrap().is_empty());
}
