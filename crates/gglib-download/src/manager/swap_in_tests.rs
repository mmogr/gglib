//! A download's files are put in place together, once each is verified, and
//! together with the model's row: through the manager, over real files.

use super::machine_tests::{Disk, Machine, completed, failed};
use super::*;
use crate::executor::Landed;

const FIRST: &str = "zeta.Q8_0-00001-of-00002.gguf";
const SECOND: &str = "zeta.Q8_0-00002-of-00002.gguf";
const LABEL: &str = "zeta.Q8_0";

/// The second shard cannot be fetched: the first, verified, is not put in
/// place, what was on disk stays, and the next try fetches the second alone.
#[tokio::test]
async fn a_failure_after_the_first_file_replaces_nothing() {
    let disk = Disk::new();
    disk.write(FIRST, "old first");
    let machine = Machine::new(&disk, &[(FIRST, "weights 1"), (SECOND, "weights 2")]).await;
    machine.fail(SECOND);

    failed(machine.download(LABEL).await);

    assert_eq!(disk.read(FIRST).as_deref(), Some("old first"));
    assert_eq!(disk.read(SECOND), None);
    assert!(disk.library.models().is_empty());
    assert_eq!(machine.fetched().len(), 2);

    machine.mend();
    completed(machine.download(LABEL).await);

    assert_eq!(machine.fetched(), [format!("owner/zeta-GGUF/{SECOND}")]);
    assert_eq!(disk.read(FIRST).as_deref(), Some("weights 1"));
    assert_eq!(disk.read(SECOND).as_deref(), Some("weights 2"));
    assert_eq!(disk.files().len(), 2, "{:?}", disk.files());
    assert_eq!(disk.records(1).len(), 2);
}

/// The library refuses the model: the old file is back, the one there was
/// none of is gone, and the next try fetches nothing again.
#[tokio::test]
async fn a_registration_that_fails_puts_every_file_back() {
    let disk = Disk::new();
    disk.write(FIRST, "old first");
    let machine = Machine::new(&disk, &[(FIRST, "weights 1"), (SECOND, "weights 2")]).await;
    disk.library.refuse_writes(true);

    let said = failed(machine.download(LABEL).await);

    assert_eq!(
        said,
        "Registration failed: Storage error: the table is gone"
    );
    assert_eq!(disk.read(FIRST).as_deref(), Some("old first"));
    assert_eq!(disk.read(SECOND), None);
    machine.fetched();

    disk.library.refuse_writes(false);
    completed(machine.download(LABEL).await);

    assert_eq!(machine.fetched(), Vec::<String>::new());
    assert_eq!(disk.read(FIRST).as_deref(), Some("weights 1"));
    assert_eq!(disk.files().len(), 2, "{:?}", disk.files());
}

/// A part that is gone by the time the files are put in place: the files
/// before it are put back, and the download fails.
#[tokio::test]
async fn a_rename_that_fails_puts_every_file_back() {
    let disk = Disk::new();
    disk.write(FIRST, "old first");
    let machine = Machine::new(&disk, &[(FIRST, "weights 1"), (SECOND, "weights 2")]).await;
    machine.queue(LABEL).await;
    let first = machine.fetch_next().await;
    machine.finish(first).await;
    let second = machine.fetch_next().await;
    let Ok(CompletedJob { file, .. }) = &second.result else {
        panic!("fetched: {:?}", second.result);
    };
    let Landed::Staged(part) = &file.landed else {
        panic!("staged: {file:?}");
    };
    std::fs::remove_file(part).unwrap();
    let id = second.started.item.id.clone();
    machine.finish(second).await;

    let said = failed(machine.ended(&id).await);

    assert!(said.contains("could not be put in place"), "{said}");
    assert_eq!(disk.read(FIRST).as_deref(), Some("old first"));
    assert_eq!(disk.read(SECOND), None);
    assert!(disk.library.models().is_empty());
}

/// A model started while the files were fetched uses one of them: nothing
/// is put in place, and every verified file waits for the next try.
#[tokio::test]
async fn a_file_served_by_the_time_of_the_swap_stops_it() {
    let disk = Disk::new();
    disk.write(FIRST, "old first");
    let machine = Machine::new(&disk, &[(FIRST, "weights 1"), (SECOND, "weights 2")]).await;
    machine.queue(LABEL).await;
    let first = machine.fetch_next().await;
    machine.finish(first).await;
    let second = machine.fetch_next().await;
    machine.serving("Zeta", disk.path(FIRST));
    let id = second.started.item.id.clone();
    machine.finish(second).await;

    let said = failed(machine.ended(&id).await);

    assert_eq!(
        said,
        format!(
            "{FIRST} is used by model 'Zeta', which is being served on port 9000. Stop its \
             server first."
        )
    );
    assert_eq!(disk.read(FIRST).as_deref(), Some("old first"));
    assert_eq!(disk.read(SECOND), None);
    assert!(disk.library.models().is_empty());
}
