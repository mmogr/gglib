//! What an update leaves on disk and in the records, whatever becomes of it:
//! through the manager, over real files.

use std::path::PathBuf;

use gglib_core::domain::{
    ComponentRole, ImageFamily, LibraryModel, ModelComponent, ModelFileRole, ModelRecords,
    NewModel, NewModelFile, recorded_files,
};
use gglib_core::paths::canonical_model_path;
use gglib_core::ports::huggingface::fake_hub::sha256_hex;
use gglib_core::ports::{FirstBytesParser, FreeBytes, ModelRepository};

use super::machine_tests::{Disk, Machine, REPO, completed, failed};
use super::*;

const FIRST: &str = "zeta-00001-of-00002.gguf";
const SECOND: &str = "zeta-00002-of-00002.gguf";
const PROJECTOR: &str = "mmproj-F16.gguf";
const LABEL: &str = "zeta";
/// The label of a repository of one file named so.
const LABEL_OLD: &str = "Zeta-old";
/// What an update that had nothing to do says.
const NOTHING: &str = "Nothing to download: every file is as it should be";

/// The repository as the model was downloaded from it.
const V1: [(&str, &str); 3] = [
    (FIRST, "weights 1"),
    (SECOND, "weights 2"),
    (PROJECTOR, "projector"),
];
/// The repository now, both shards changed.
const V2: [(&str, &str); 3] = [
    (FIRST, "weights 1 new"),
    (SECOND, "weights 2 new"),
    (PROJECTOR, "projector"),
];

/// A disk with a model downloaded while the repository held `files`.
async fn downloaded(files: &[(&str, &str)], label: &str) -> Disk {
    let disk = Disk::new();
    let machine = Machine::new(&disk, files).await;
    completed(machine.download(label).await);
    disk
}

/// Every one of `files` is on disk as it is here.
fn holds(disk: &Disk, files: &[(&str, &str)]) {
    for (path, bytes) in files {
        assert_eq!(disk.read(path).as_deref(), Some(*bytes), "{path}");
    }
}

/// `path` of [`REPO`], as a server's log names it.
fn of_repo(path: &str) -> String {
    format!("{REPO}/{path}")
}

/// A file that changed on the Hub, one damaged on disk and one that is
/// missing are put right alike, and the rest is kept.
#[tokio::test]
async fn a_changed_a_damaged_and_a_missing_file_are_put_right() {
    let disk = downloaded(&V1, LABEL).await;
    disk.write(FIRST, "weights X");
    std::fs::remove_file(disk.path(PROJECTOR)).unwrap();

    let now = [V1[0], V2[1], V1[2]];
    let machine = Machine::new(&disk, &now).await;
    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, "3 files downloaded");
    holds(&disk, &now);
    assert_eq!(disk.files().len(), 3, "{:?}", disk.files());
    assert_eq!(disk.records(1)[1].1, sha256_hex(b"weights 2 new"));
    assert_eq!(disk.library.models().len(), 1);
}

#[tokio::test]
async fn a_model_that_is_up_to_date_and_whole_fetches_nothing() {
    let disk = downloaded(&V1, LABEL).await;
    let records = disk.records(1);
    let machine = Machine::new(&disk, &V1).await;

    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, NOTHING);
    assert_eq!(machine.fetched(), Vec::<String>::new());
    holds(&disk, &V1);
    assert_eq!(disk.records(1), records);
}

/// The second shard cannot be fetched: the model is the old one whole, its
/// bytes and its records, and the next try fetches that shard alone.
#[tokio::test]
async fn an_update_that_fails_part_way_leaves_the_old_model_whole() {
    let disk = downloaded(&V1, LABEL).await;
    let records = disk.records(1);
    let machine = Machine::new(&disk, &V2).await;
    machine.fail(SECOND);

    failed(machine.upgrade(1).await);

    holds(&disk, &V1);
    assert_eq!(disk.records(1), records);
    assert_eq!(machine.fetched(), [of_repo(FIRST), of_repo(SECOND)]);

    machine.mend();
    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, "2 files downloaded, 1 already matched");
    assert_eq!(machine.fetched(), [of_repo(SECOND)]);
    holds(&disk, &V2);
    assert_eq!(disk.files().len(), 3, "{:?}", disk.files());
}

#[tokio::test]
async fn an_update_the_library_refuses_puts_every_old_file_back() {
    let disk = downloaded(&V1, LABEL).await;
    let records = disk.records(1);
    let machine = Machine::new(&disk, &V2).await;
    disk.library.refuse_writes(true);

    let said = failed(machine.upgrade(1).await);

    assert!(said.starts_with("Registration failed: "), "{said}");
    holds(&disk, &V1);
    assert_eq!(disk.records(1), records);
    assert!(
        disk.files().iter().all(|file| !file.ends_with(".replaced")),
        "{:?}",
        disk.files()
    );
}

/// A process killed after it had put the first shard in place and before
/// the second: the next update keeps the new shard by its bytes, puts the
/// other in, writes the records and clears both old copies.
#[tokio::test]
async fn what_a_kill_in_the_middle_of_a_swap_left_is_put_right() {
    let disk = downloaded(&V1, LABEL).await;
    disk.write(FIRST, V2[0].1);
    disk.write(&format!("{FIRST}.replaced"), V1[0].1);
    disk.write(&format!("{SECOND}.replaced"), V1[1].1);
    let machine = Machine::new(&disk, &V2).await;

    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, "1 file downloaded, 2 already matched");
    holds(&disk, &V2);
    assert_eq!(disk.files().len(), 3, "{:?}", disk.files());
    assert_eq!(disk.records(1)[0].1, sha256_hex(b"weights 1 new"));
}

/// The uploader split the model's one file: no old file is left, and what
/// no record names, beside it, is.
#[tokio::test]
async fn a_split_model_leaves_no_old_file_and_every_file_of_the_owners() {
    let disk = downloaded(&[("zeta.gguf", "weights whole")], LABEL).await;
    disk.write("notes.txt", "mine");
    disk.write("zeta-my-own.gguf", "mine too");
    let split = [V1[0], V1[1]];
    let machine = Machine::new(&disk, &split).await;

    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, "2 files downloaded, 1 removed");
    assert_eq!(disk.read("zeta.gguf"), None);
    holds(
        &disk,
        &[
            split[0],
            split[1],
            ("notes.txt", "mine"),
            ("zeta-my-own.gguf", "mine too"),
        ],
    );
    assert_eq!(disk.files().len(), 4, "{:?}", disk.files());
}

/// Two sizes of one repository share its projector, and the repository
/// renamed it. The first update leaves the old one, which the other model
/// uses; the second, after which none does, deletes it.
#[tokio::test]
async fn a_file_another_model_uses_stays_until_none_does() {
    let sizes = [
        ("zeta-Q4_K_M.gguf", "weights 4"),
        ("zeta-Q8_0.gguf", "weights 8"),
    ];
    let disk = Disk::new();
    let machine = Machine::new(&disk, &[sizes[0], sizes[1], (PROJECTOR, "projector")]).await;
    completed(machine.download("Q4_K_M").await);
    completed(machine.download("Q8_0").await);

    let renamed = ("mmproj-BF16.gguf", "projector new");
    let machine = Machine::new(&disk, &[sizes[0], sizes[1], renamed]).await;
    let first = completed(machine.upgrade(1).await);

    assert_eq!(first, "1 file downloaded, 1 already matched");
    holds(&disk, &[(PROJECTOR, "projector"), renamed]);
    let linked = disk.model(1).projector_path.unwrap();
    assert!(linked.ends_with(renamed.0), "{linked:?}");

    let second = completed(machine.upgrade(2).await);
    assert_eq!(
        second,
        "Nothing to download: every file is as it should be; 1 old file removed"
    );
    assert_eq!(disk.read(PROJECTOR), None);
}

/// The repository has no projector any more: the model's own link still
/// uses the one it has, so it stays, linked.
#[tokio::test]
async fn a_projector_with_no_successor_stays_with_the_model() {
    let disk = downloaded(&V1, LABEL).await;
    let linked = disk.model(1).projector_path;
    let machine = Machine::new(&disk, &V2[..2]).await;

    completed(machine.upgrade(1).await);

    holds(&disk, &[(PROJECTOR, "projector")]);
    assert_eq!(disk.model(1).projector_path, linked);
}

/// The model's owner linked a projector by hand, in the model's own folder.
/// The repository changed its own: the hand-made link and its file stay, and
/// the old downloaded one, which nothing uses, goes.
#[tokio::test]
async fn a_projector_linked_by_hand_stays_linked_and_on_disk() {
    let disk = downloaded(&V1, LABEL).await;
    disk.write("my-mmproj.gguf", "projector mine");
    let mine = canonical_model_path(&disk.path("my-mmproj.gguf")).unwrap();
    disk.edit(1, |model| model.projector_path = Some(mine.clone()))
        .await;
    let renamed = ("mmproj-BF16.gguf", "projector new");
    let machine = Machine::new(&disk, &[V1[0], V1[1], renamed]).await;

    let said = completed(machine.upgrade(1).await);

    assert!(
        said.starts_with("1 file downloaded, 2 already matched, 1 removed. Its projector"),
        "{said}"
    );
    assert_eq!(disk.model(1).projector_path, Some(mine));
    holds(&disk, &[("my-mmproj.gguf", "projector mine"), renamed]);
    assert_eq!(disk.read(PROJECTOR), None);
}

/// The new shards are on disk already, so nothing is to be replaced, and
/// the old file, which would be deleted, is being served: the update stops.
#[tokio::test]
async fn a_served_file_that_would_only_be_deleted_stops_the_update() {
    let disk = downloaded(&[("zeta.gguf", "weights whole")], LABEL).await;
    disk.write(FIRST, V1[0].1);
    disk.write(SECOND, V1[1].1);
    let records = disk.records(1);
    let machine = Machine::new(&disk, &V1[..2]).await;
    let served = canonical_model_path(&disk.path("zeta.gguf")).unwrap();
    machine.serving("Zeta", served);

    let said = failed(machine.upgrade(1).await);

    assert_eq!(
        said,
        "zeta.gguf is used by model 'Zeta', which is being served on port 9000. Stop its server \
         first."
    );
    holds(&disk, &[("zeta.gguf", "weights whole")]);
    assert_eq!(disk.records(1), records);
}

/// The same update is refused before a byte of it is fetched.
#[tokio::test]
async fn an_update_that_would_delete_a_served_file_is_refused_before_it_fetches() {
    let disk = downloaded(&[("zeta.gguf", "weights whole")], LABEL).await;
    let machine = Machine::new(&disk, &V1[..2]).await;
    let served = canonical_model_path(&disk.path("zeta.gguf")).unwrap();
    machine.serving("Zeta", served);

    let said = failed(machine.upgrade(1).await);

    assert!(
        said.starts_with("zeta.gguf is used by model 'Zeta'"),
        "{said}"
    );
    assert_eq!(machine.fetched(), Vec::<String>::new());
    assert_eq!(disk.files().len(), 1, "{:?}", disk.files());
}

/// The old file is one of the new ones under another name: a hard link
/// stands for the old spelling on a disk that ignores case. It is not
/// deleted, and being served does not stop the update.
#[tokio::test]
async fn an_old_file_that_is_a_new_one_is_neither_deleted_nor_asked_about() {
    let disk = downloaded(&[("Zeta-old.gguf", "weights")], LABEL_OLD).await;
    let old = disk.path("Zeta-old.gguf");
    std::fs::hard_link(&old, disk.path("zeta-new.gguf")).unwrap();
    disk.edit(1, |model| model.variant_label = Some("zeta-new".to_owned()))
        .await;
    let machine = Machine::new(&disk, &[("zeta-new.gguf", "weights")]).await;
    machine.serving("Zeta", canonical_model_path(&old).unwrap());

    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, NOTHING);
    holds(
        &disk,
        &[("Zeta-old.gguf", "weights"), ("zeta-new.gguf", "weights")],
    );
}

/// Whether this disk takes two spellings of a name for one file.
fn ignores_case(disk: &Disk) -> bool {
    disk.write("Case", "");
    let ignores = disk.path("cASE").exists();
    std::fs::remove_file(disk.path("Case")).unwrap();
    ignores
}

/// The uploader renamed the file, or its folder, by case alone, with other
/// bytes or the same. The model keeps its file, its records lead to it, and
/// the next update fetches nothing. On a disk that ignores case the old
/// spelling is the new file; on any other it is a file of its own, and goes.
#[tokio::test]
async fn a_rename_by_case_alone_keeps_the_model_and_its_records() {
    for (old, new) in [
        ("Zeta-Q8_0.gguf", "zeta-Q8_0.gguf"),
        ("Q8_0/zeta.gguf", "q8_0/zeta.gguf"),
    ] {
        for bytes in ["weights old", "weights new!"] {
            let label = old.trim_end_matches(".gguf").trim_start_matches("Q8_0/");
            let disk = downloaded(&[(old, "weights old"), V1[2]], label).await;
            let one_file = ignores_case(&disk);
            let machine = Machine::new(&disk, &[(new, bytes), V1[2]]).await;

            completed(machine.upgrade(1).await);

            holds(&disk, &[(new, bytes), V1[2]]);
            assert_eq!(disk.files().len(), 2, "{:?}", disk.files());
            let held = LibraryModel {
                model: disk.model(1),
                records: disk.library.records(),
            };
            for path in recorded_files(&held.model, &held.records) {
                assert!(path.is_file(), "{} ({one_file})", path.display());
            }
            assert!(held.own_folder().is_some());
            machine.fetched();
            assert_eq!(completed(machine.upgrade(1).await), NOTHING);
            assert_eq!(machine.fetched(), Vec::<String>::new());
        }
    }
}

/// The file renamed by case alone is being served. Where the disk ignores
/// case its name is the new file's, which has its bytes, so nothing is
/// replaced or deleted and the update goes on. On any other disk the old file
/// would be deleted, so the update is refused before it fetches.
#[tokio::test]
async fn a_served_file_renamed_by_case_alone_is_never_deleted() {
    let disk = downloaded(&[("Zeta-Q8_0.gguf", "weights")], "Zeta-Q8_0").await;
    let machine = Machine::new(&disk, &[("zeta-Q8_0.gguf", "weights")]).await;
    let served = canonical_model_path(&disk.path("Zeta-Q8_0.gguf")).unwrap();
    machine.serving("Zeta", served);

    let ended = machine.upgrade(1).await;

    if ignores_case(&disk) {
        assert_eq!(completed(ended), NOTHING);
    } else {
        let said = failed(ended);
        assert!(said.starts_with("Zeta-Q8_0.gguf is used by"), "{said}");
    }
    assert_eq!(machine.fetched(), Vec::<String>::new());
    assert_eq!(disk.read("Zeta-Q8_0.gguf").as_deref(), Some("weights"));
}

/// A process killed in the middle of a swap left the old copy of a file,
/// and the repository has no such file by the next update: the file and its
/// copy both go.
#[tokio::test]
async fn the_copy_of_an_old_file_goes_with_it() {
    let disk = downloaded(&[("zeta.gguf", "weights v1")], LABEL).await;
    disk.write("zeta.gguf", "weights v2");
    disk.write("zeta.gguf.replaced", "weights v1");
    let machine = Machine::new(&disk, &V1[..2]).await;

    completed(machine.upgrade(1).await);

    holds(&disk, &V1[..2]);
    assert_eq!(disk.files().len(), 2, "{:?}", disk.files());
}

/// The library cannot be read once the model is registered: what uses the
/// old file is not known, so it stays, and the message says so.
#[tokio::test]
async fn nothing_is_deleted_when_the_library_cannot_be_read() {
    let disk = downloaded(&[("zeta.gguf", "weights whole")], LABEL).await;
    let machine = Machine::new(&disk, &V1[..2]).await;
    disk.library.refuse_reads_after_a_write(true);

    let said = completed(machine.upgrade(1).await);

    assert!(said.contains("Its old files were not deleted: "), "{said}");
    holds(&disk, &[("zeta.gguf", "weights whole"), V1[0], V1[1]]);
}

/// The first shard matched, and is gone by the time the second is in: the
/// download fails with nothing replaced and the second kept for the next.
#[tokio::test]
async fn a_file_that_goes_while_the_rest_is_fetched_stops_the_swap() {
    for left in [None, Some("another")] {
        let disk = downloaded(&V1[..2], LABEL).await;
        let records = disk.records(1);
        let machine = Machine::new(&disk, &[V1[0], V2[1]]).await;
        let id = machine.manager.queue_upgrade_download(1).await.unwrap();
        let first = machine.fetch_next().await;
        machine.finish(first).await;
        match left {
            Some(bytes) => disk.write(FIRST, bytes),
            None => std::fs::remove_file(disk.path(FIRST)).unwrap(),
        }
        let second = machine.fetch_next().await;
        machine.finish(second).await;

        let said = failed(machine.ended(&id).await);

        let gone = format!("{FIRST} was changed or removed while the download ran");
        assert!(said.ends_with(&gone), "{said}");
        assert_eq!(disk.read(SECOND).as_deref(), Some(V1[1].1));
        assert_eq!(disk.records(1), records);
        machine.fetched();
        completed(machine.upgrade(1).await);
        assert_eq!(machine.fetched(), [of_repo(FIRST)]);
    }
}

/// The models directory was changed after the model was downloaded: its
/// files are brought up to date where they are.
#[tokio::test]
async fn an_update_writes_into_the_models_own_folder() {
    let disk = downloaded(&V1, LABEL).await;
    let elsewhere = tempfile::tempdir().unwrap();
    let now = elsewhere.path().to_path_buf();
    let parser = Arc::new(FirstBytesParser);
    let machine = Machine::with(&disk, &[(REPO, &V2)], parser, |config| {
        DownloadManagerConfig {
            models_directory: Some(now.clone()),
            ..config
        }
    })
    .await;

    completed(machine.upgrade(1).await);

    holds(&disk, &V2);
    assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
}

/// The model's folder is gone: its files are brought to the models directory
/// as it is now, and the model with them.
#[tokio::test]
async fn an_update_of_a_model_whose_folder_is_gone_goes_to_the_models_directory() {
    let disk = downloaded(&V1, LABEL).await;
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::remove_dir_all(disk.path("")).unwrap();
    let now = elsewhere.path().to_path_buf();
    let parser = Arc::new(FirstBytesParser);
    let machine = Machine::with(&disk, &[(REPO, &V2)], parser, |config| {
        DownloadManagerConfig {
            models_directory: Some(now.clone()),
            ..config
        }
    })
    .await;

    completed(machine.upgrade(1).await);

    let first = elsewhere.path().join("owner_zeta-GGUF").join(FIRST);
    assert_eq!(std::fs::read_to_string(&first).unwrap(), V2[0].1);
    assert_eq!(
        disk.model(1).file_path,
        canonical_model_path(&first).unwrap()
    );
}

/// A model whose file was pointed elsewhere by its owner, under another name
/// or its own, is brought to the models directory. Nothing beside the file
/// they chose is touched, a file that has a recorded file's name included:
/// it may be another model's projector.
#[tokio::test]
async fn nothing_is_replaced_or_deleted_beside_a_file_the_owner_chose() {
    for chosen in ["chosen.gguf", FIRST] {
        let disk = downloaded(&V1, LABEL).await;
        let theirs = tempfile::tempdir().unwrap();
        for (name, bytes) in [(chosen, "weights mine"), (PROJECTOR, "another model's")] {
            std::fs::write(theirs.path().join(name), bytes).unwrap();
        }
        let file = canonical_model_path(&theirs.path().join(chosen)).unwrap();
        disk.edit(1, |model| model.file_path = file).await;
        let machine = Machine::new(&disk, &V2).await;

        completed(machine.upgrade(1).await);

        let beside = |name: &str| std::fs::read_to_string(theirs.path().join(name)).unwrap();
        assert_eq!(beside(chosen), "weights mine");
        assert_eq!(beside(PROJECTOR), "another model's");
        holds(&disk, &V2);
    }
}

/// `disk` with model 1 pointed at its first shard in a folder of its
/// owner's, which holds `files`.
async fn moved(disk: &Disk, files: &[(&str, &str)]) -> tempfile::TempDir {
    let theirs = tempfile::tempdir().unwrap();
    for (name, bytes) in files {
        std::fs::write(theirs.path().join(name), bytes).unwrap();
        let _ = std::fs::remove_file(disk.path(name));
    }
    let file = canonical_model_path(&theirs.path().join(FIRST)).unwrap();
    disk.edit(1, |model| model.file_path = file).await;
    theirs
}

/// The owner moved the weights and pointed the model at them. They are what
/// the repository holds, so the model stays there and nothing is fetched,
/// and the projector it left behind is still its own.
#[tokio::test]
async fn a_healthy_model_its_owner_moved_stays_where_it_is() {
    let disk = downloaded(&V1, LABEL).await;
    let theirs = moved(&disk, &V1[..2]).await;
    let aside = format!("{FIRST}.replaced");
    std::fs::write(theirs.path().join(&aside), "theirs").unwrap();
    let (file, linked) = (disk.model(1).file_path, disk.model(1).projector_path);
    let machine = Machine::new(&disk, &V1).await;

    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, NOTHING);
    assert_eq!(machine.fetched(), Vec::<String>::new());
    let model = disk.model(1);
    assert_eq!((&model.file_path, &model.projector_path), (&file, &linked));
    let records = disk.library.records();
    for (path, record) in recorded_files(&model, &records).iter().zip(&records) {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(sha256_hex(&bytes), record.sha256, "{}", path.display());
    }
    let copy = std::fs::read_to_string(theirs.path().join(aside)).unwrap();
    assert_eq!(copy, "theirs", "nothing in their folder is deleted");
}

/// One shard of a moved model is missing, or not what the repository holds:
/// the whole model goes to the models directory, and the message says where
/// the old file is.
#[tokio::test]
async fn a_moved_model_that_is_not_whole_goes_to_the_models_directory() {
    for there in [vec![V1[0]], vec![V1[0], (SECOND, "weights X")]] {
        let disk = downloaded(&V1[..2], LABEL).await;
        let theirs = moved(&disk, &there).await;
        let _ = std::fs::remove_file(disk.path(SECOND));
        let file = disk.model(1).file_path;
        let machine = Machine::new(&disk, &V1[..2]).await;

        let said = completed(machine.upgrade(1).await);

        let left = format!(
            "2 files downloaded. Its old file was left at {}",
            file.display()
        );
        assert_eq!(said, left);
        holds(&disk, &V1[..2]);
        for (name, bytes) in there {
            let held = std::fs::read_to_string(theirs.path().join(name)).unwrap();
            assert_eq!(held, bytes);
        }
        let first = canonical_model_path(&disk.path(FIRST)).unwrap();
        assert_eq!(disk.model(1).file_path, first);
    }
}

// ── Room ─────────────────────────────────────────────────────────────────

/// The second shard is damaged and as long as it should be, so it counts
/// only as its turn comes: then it is what is still to come, and the first,
/// which matched, is not.
#[tokio::test]
async fn the_room_is_counted_from_the_file_at_hand() {
    let now = [V1[0], V2[1]];
    let disk = downloaded(&now, LABEL).await;
    disk.write(SECOND, "weights 2 bad");
    let machine = with_free(&disk, &now, Some(12)).await;

    let said = failed(machine.upgrade(1).await);

    assert!(said.contains("13 B are still to be downloaded"), "{said}");
}

/// `disk` with `free` bytes free, as the manager is told it.
async fn with_free(disk: &Disk, files: &[(&str, &str)], free: Option<u64>) -> Machine {
    let parser = Arc::new(FirstBytesParser);
    Machine::with(disk, &[(REPO, files)], parser, |config| {
        DownloadManagerConfig {
            free_bytes: Some(FreeBytes::new(move |_| free)),
            ..config
        }
    })
    .await
}

/// The disk cannot hold the new files beside the old: the update says both
/// sizes and stops with no byte fetched. One whose room is not known goes
/// on.
#[tokio::test]
async fn an_update_the_disk_has_no_room_for_fetches_nothing() {
    let disk = downloaded(&V1, LABEL).await;
    let machine = with_free(&disk, &V2, Some(25)).await;

    let said = failed(machine.upgrade(1).await);

    assert_eq!(
        said,
        "There is not enough room on the disk: 26 B are still to be downloaded, and 25 B are free."
    );
    assert_eq!(machine.fetched(), Vec::<String>::new());
    holds(&disk, &V1);

    for enough in [Some(26), None] {
        let machine = with_free(&disk, &V2, enough).await;
        completed(machine.upgrade(1).await);
        disk.write(FIRST, "weights");
        disk.write(SECOND, "weights");
    }
}

// ── An image model's components ──────────────────────────────────────────

const VAE_REPO: &str = "unsloth/FLUX.1-schnell";
const VAE: &str = "ae.safetensors";

/// A Flux.1 model in the library: its weights, and a VAE in its own
/// repository's folder, which holds `on_disk` and is recorded as `old vae`.
/// The text encoders are linked by hand to files of its owner's. Answers the
/// VAE's path on disk.
async fn flux(disk: &Disk, on_disk: &str) -> PathBuf {
    disk.write("flux-Q8_0.gguf", "weights old");
    let folder = disk.models.path().join("unsloth_FLUX.1-schnell");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(VAE), on_disk).unwrap();
    let vae = canonical_model_path(&folder.join(VAE)).unwrap();
    let role = ComponentRole::Vae;
    let mut model = NewModel::new(
        "flux".to_owned(),
        disk.path("flux-Q8_0.gguf"),
        None,
        chrono::Utc::now(),
    );
    model.hf_repo_id = Some(REPO.to_owned());
    model.variant_label = Some("flux-Q8_0".to_owned());
    model.image_family = Some(ImageFamily::Flux1);
    let link = |role, path: PathBuf| ModelComponent { role, path };
    model.components = vec![
        link(role, vae.clone()),
        link(ComponentRole::ClipL, disk.path("my-clip")),
        link(ComponentRole::T5xxl, disk.path("my-t5")),
    ];
    let record = |index, path: &str, role, bytes: &str| NewModelFile {
        file_index: index,
        file_path: path.to_owned(),
        role,
        size: bytes.len() as u64,
        sha256: sha256_hex(bytes.as_bytes()),
    };
    let records = ModelRecords {
        files: vec![
            record(0, "flux-Q8_0.gguf", ModelFileRole::Weights, "weights old"),
            record(
                1,
                &vae.to_string_lossy(),
                ModelFileRole::Component(role),
                "old vae",
            ),
        ],
        ..ModelRecords::default()
    };
    disk.library
        .store(&model, None, Some(&records))
        .await
        .unwrap();
    vae
}

/// The Hub with both the weights and the VAE changed.
async fn flux_machine(disk: &Disk) -> Machine {
    let repos: [(&str, &[(&str, &str)]); 2] = [
        (REPO, &[("flux-Q8_0.gguf", "weights new")]),
        (VAE_REPO, &[(VAE, "a newer vae")]),
    ];
    Machine::with(disk, &repos, Arc::new(FirstBytesParser), |config| config).await
}

/// The VAE on disk is as it was recorded, and its repository has a newer
/// one: it is kept, and recorded as it was. The components linked by hand are
/// not asked about.
#[tokio::test]
async fn a_component_as_it_was_recorded_is_kept_though_the_hub_has_a_newer_one() {
    let disk = Disk::new();
    let vae = flux(&disk, "old vae").await;
    let machine = flux_machine(&disk).await;

    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, "1 file downloaded, 1 already matched");
    assert_eq!(std::fs::read_to_string(&vae).unwrap(), "old vae");
    assert_eq!(disk.read("flux-Q8_0.gguf").as_deref(), Some("weights new"));
    let record = (vae.to_string_lossy().into_owned(), sha256_hex(b"old vae"));
    assert_eq!(disk.records(1)[1], record);
    let mut asked = machine.hub.snapshots_asked.lock().unwrap().clone();
    asked.sort();
    assert_eq!(asked, [REPO, VAE_REPO]);
}

/// A damaged VAE is replaced by the one its repository holds, where it is,
/// and recorded so.
#[tokio::test]
async fn a_damaged_component_is_fetched_from_its_own_repository() {
    let disk = Disk::new();
    let vae = flux(&disk, "bad vae").await;
    let machine = flux_machine(&disk).await;

    let said = completed(machine.upgrade(1).await);

    assert_eq!(said, "2 files downloaded");
    assert_eq!(std::fs::read_to_string(&vae).unwrap(), "a newer vae");
    assert_eq!(disk.records(1)[1].1, sha256_hex(b"a newer vae"));
    assert_eq!(disk.model(1).components[0].path, vae);
}

/// The model has no file in one role: the update brings the recipe's, as a
/// first download does. Its VAE was relinked by hand to another file, so the
/// one the record names is no file of the model's,
/// and nothing is fetched for that role.
#[tokio::test]
async fn an_update_completes_an_image_model_and_leaves_what_was_linked_by_hand() {
    const CLIP_REPO: &str = "comfyanonymous/flux_text_encoders";
    const CLIP: &str = "clip_l.safetensors";
    let disk = Disk::new();
    let vae = flux(&disk, "bad vae").await;
    disk.write("my-vae", "vae mine");
    let mine = canonical_model_path(&disk.path("my-vae")).unwrap();
    disk.edit(1, |model| {
        model
            .components
            .retain(|link| link.role != ComponentRole::ClipL);
        model.components[0].path = mine.clone();
    })
    .await;
    let repos: [(&str, &[(&str, &str)]); 3] = [
        (REPO, &[("flux-Q8_0.gguf", "weights old")]),
        (VAE_REPO, &[(VAE, "a newer vae")]),
        (CLIP_REPO, &[(CLIP, "clip")]),
    ];
    let machine = Machine::with(&disk, &repos, Arc::new(FirstBytesParser), |config| config).await;

    completed(machine.upgrade(1).await);

    assert_eq!(machine.fetched(), [format!("{CLIP_REPO}/{CLIP}")]);
    let clip = disk.models.path().join("comfyanonymous_flux_text_encoders");
    assert_eq!(std::fs::read_to_string(clip.join(CLIP)).unwrap(), "clip");
    assert_eq!(std::fs::read_to_string(&vae).unwrap(), "bad vae");
    assert_eq!(disk.model(1).components[0].path, mine);
}
