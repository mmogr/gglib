//! Tests for [`update_check`] and [`update_line`].

use super::*;
use crate::domain::ComponentRole;
use crate::ports::huggingface::fake_hub::{hub_file, repo_info, undigested_file};

const REPO: &str = "owner/zeta-GGUF";
const WEIGHTS: &str = "zeta.Q8_0.gguf";
const PROJECTOR: &str = "mmproj-F16.gguf";

/// `REPO` at `commit`, holding `files`.
fn snapshot(commit: &str, files: Vec<HfFileInfo>) -> RepoSnapshot {
    RepoSnapshot {
        commit: commit.to_owned(),
        info: repo_info(REPO),
        files,
    }
}

/// The label `snapshot` gives its weights, as a download stores it: that
/// of its one variant that is no projector.
fn label_of(snapshot: &RepoSnapshot) -> String {
    snapshot
        .variants()
        .into_iter()
        .find(|variant| !variant.file_paths[0].contains("mmproj"))
        .expect("a model's variant")
        .label
}

/// The record of `path`, in `role`, with `sha256`.
fn record(index: i32, path: &str, role: ModelFileRole, sha256: &str) -> ModelFile {
    ModelFile {
        model_id: 1,
        file_index: index,
        file_path: path.to_owned(),
        role,
        size: 1,
        sha256: sha256.to_owned(),
    }
}

fn weights(index: i32, path: &str, sha256: &str) -> ModelFile {
    record(index, path, ModelFileRole::Weights, sha256)
}

/// What `check` says of each file, in its order.
fn changes(check: &UpdateCheck) -> Vec<(FileChangeKind, &str)> {
    check
        .changes
        .iter()
        .map(|c| (c.change, c.path.as_str()))
        .collect()
}

/// A commit that changes only the README changes none of the model's
/// files: the check compares files, not commits.
#[test]
fn a_commit_that_changes_only_the_readme_is_up_to_date() {
    let records = [weights(0, WEIGHTS, "w")];
    let before = snapshot(
        "1111",
        vec![hub_file(WEIGHTS, 1, "w"), hub_file("README.md", 1, "r1")],
    );
    let after = snapshot(
        "2222",
        vec![hub_file(WEIGHTS, 1, "w"), hub_file("README.md", 2, "r2")],
    );

    let then = update_check(1, &records, &before, &label_of(&before)).unwrap();
    let now = update_check(1, &records, &after, &label_of(&after)).unwrap();

    assert_eq!(then, now);
    assert!(now.up_to_date);
    assert!(now.changes.is_empty());
    assert_eq!(now.line, "Up to date");
}

/// A shard the Hub gives another SHA-256 is one changed file, by its path.
#[test]
fn a_changed_shard_is_one_changed_file() {
    let first = "zeta.Q8_0-00001-of-00002.gguf";
    let second = "zeta.Q8_0-00002-of-00002.gguf";
    let records = [weights(0, first, "a"), weights(1, second, "b")];
    let now = snapshot(
        "c",
        vec![hub_file(first, 1, "a"), hub_file(second, 1, "b-new")],
    );

    let check = update_check(1, &records, &now, &label_of(&now)).unwrap();

    assert!(!check.up_to_date);
    assert_eq!(changes(&check), [(FileChangeKind::Changed, second)]);
    assert_eq!(check.line, "1 file changed");
}

/// A projector the Hub gives another SHA-256 is one changed file; the
/// repository's other projector is not compared.
#[test]
fn a_changed_projector_is_one_changed_file() {
    let records = [
        weights(0, WEIGHTS, "w"),
        record(1, PROJECTOR, ModelFileRole::Projector, "p-old"),
    ];
    let now = snapshot(
        "c",
        vec![
            hub_file(WEIGHTS, 1, "w"),
            hub_file(PROJECTOR, 1, "p-new"),
            hub_file("mmproj-BF16.gguf", 1, "other"),
        ],
    );

    let check = update_check(1, &records, &now, &label_of(&now)).unwrap();

    assert_eq!(changes(&check), [(FileChangeKind::Changed, PROJECTOR)]);
    assert_eq!(check.line, "1 file changed");
}

/// A projector the repository does not hold is gone.
#[test]
fn a_projector_the_repository_dropped_is_gone() {
    let records = [
        weights(0, WEIGHTS, "w"),
        record(1, PROJECTOR, ModelFileRole::Projector, "p"),
    ];
    let now = snapshot("c", vec![hub_file(WEIGHTS, 1, "w")]);

    let check = update_check(1, &records, &now, &label_of(&now)).unwrap();

    assert_eq!(changes(&check), [(FileChangeKind::Gone, PROJECTOR)]);
    assert_eq!(check.line, "1 file gone");
}

/// A variant split again into another number of shards reads as the new
/// shards added and the old ones gone.
#[test]
fn a_variant_split_again_reads_as_files_added_and_gone() {
    let old = [
        "zeta.Q8_0-00001-of-00002.gguf",
        "zeta.Q8_0-00002-of-00002.gguf",
    ];
    let new = [
        "zeta.Q8_0-00001-of-00003.gguf",
        "zeta.Q8_0-00002-of-00003.gguf",
        "zeta.Q8_0-00003-of-00003.gguf",
    ];
    let records = [weights(0, old[0], "a"), weights(1, old[1], "b")];
    let now = snapshot("c", new.iter().map(|path| hub_file(path, 1, "n")).collect());

    let check = update_check(1, &records, &now, &label_of(&now)).unwrap();

    assert_eq!(
        changes(&check),
        [
            (FileChangeKind::Added, new[0]),
            (FileChangeKind::Added, new[1]),
            (FileChangeKind::Added, new[2]),
            (FileChangeKind::Gone, old[0]),
            (FileChangeKind::Gone, old[1]),
        ]
    );
    assert_eq!(check.line, "3 files added, 2 gone");
}

/// An image model's component is recorded by its full path, in a
/// repository of its own: it is skipped by its role, never read as gone.
#[test]
fn an_image_models_component_records_are_not_reported() {
    let records = [
        weights(0, WEIGHTS, "w"),
        record(
            1,
            "/models/owner_vae/ae.safetensors",
            ModelFileRole::Component(ComponentRole::Vae),
            "v",
        ),
    ];
    let now = snapshot("c", vec![hub_file(WEIGHTS, 1, "w")]);

    let check = update_check(1, &records, &now, &label_of(&now)).unwrap();

    assert!(check.up_to_date, "{check:?}");
}

/// A model with no records has every file of its variant to fetch.
#[test]
fn a_model_with_no_records_has_every_file_of_its_variant_added() {
    let now = snapshot("c", vec![hub_file(WEIGHTS, 1, "w")]);

    let check = update_check(1, &[], &now, &label_of(&now)).unwrap();

    assert_eq!(changes(&check), [(FileChangeKind::Added, WEIGHTS)]);
    assert_eq!(check.line, "1 file added");
}

/// Changed files come first, then added, then gone, each by path,
/// whatever order the records and the Hub list them in.
#[test]
fn changes_are_listed_changed_then_added_then_gone_each_by_path() {
    let first = "zeta.Q8_0-00001-of-00002.gguf";
    let second = "zeta.Q8_0-00002-of-00002.gguf";
    let records = [
        weights(0, second, "old"),
        weights(1, "zeta.Q8_0.gguf", "old"),
        record(2, PROJECTOR, ModelFileRole::Projector, "p"),
    ];
    let now = snapshot(
        "c",
        vec![hub_file(second, 1, "new"), hub_file(first, 1, "new")],
    );

    let check = update_check(1, &records, &now, &label_of(&now)).unwrap();

    assert_eq!(
        changes(&check),
        [
            (FileChangeKind::Changed, second),
            (FileChangeKind::Added, first),
            (FileChangeKind::Gone, PROJECTOR),
            (FileChangeKind::Gone, "zeta.Q8_0.gguf"),
        ]
    );
    assert_eq!(check.line, "1 file changed, 1 added, 2 gone");
}

/// A label the repository does not have is the Hub's not-found, and its
/// sentence names the label and says nothing on disk changed.
#[test]
fn a_label_the_repository_no_longer_has_is_refused_by_name() {
    let records = [weights(0, WEIGHTS, "w")];
    let now = snapshot("c", vec![hub_file("other.Q4_K_M.gguf", 1, "w")]);

    let refused = update_check(1, &records, &now, "Q8_0").unwrap_err();

    assert!(
        matches!(
            &refused,
            UpdateCheckError::Hub(HfPortError::QuantizationNotFound { quantization, .. })
                if quantization == "Q8_0"
        ),
        "{refused:?}"
    );
    assert_eq!(
        refused.to_string(),
        "No variant of owner/zeta-GGUF is labelled 'Q8_0' any more, so this model's files \
         cannot be found there. The files on disk are as they were"
    );
}

/// The uploader added a second size, which cut the label the two share: the
/// model's file is still there, so it reads up to date.
#[test]
fn a_model_whose_label_changed_under_it_reads_up_to_date() {
    let records = [weights(0, WEIGHTS, "w")];
    let now = snapshot(
        "c",
        vec![
            hub_file(WEIGHTS, 1, "w"),
            hub_file("zeta.Q4_K_M.gguf", 1, "o"),
        ],
    );

    let check = update_check(1, &records, &now, "zeta.Q8_0").unwrap();

    assert!(check.up_to_date, "{check:?}");
    assert_eq!(now.variants()[1].label, "Q8_0", "the label did change");
}

/// The same weights split into other parts are the model's still: its file
/// reads gone and the parts added.
#[test]
fn a_model_split_into_parts_reads_them_added_and_its_file_gone() {
    let records = [weights(0, WEIGHTS, "w")];
    let now = snapshot(
        "c",
        vec![
            hub_file("zeta.Q8_0-00001-of-00002.gguf", 1, "a"),
            hub_file("zeta.Q8_0-00002-of-00002.gguf", 1, "b"),
        ],
    );

    let check = update_check(1, &records, &now, "gone").unwrap();

    assert_eq!(check.line, "2 files added, 1 gone");
}

/// A stored label is compared with the repository's labels as it is, case
/// ignored, never read as a request: a variant that holds it only as a
/// token (`UD-Q4_K_M`) is not the model's.
#[test]
fn a_label_only_another_variant_holds_as_a_token_is_not_found() {
    let records = [weights(0, "zeta.Q4_K_M.gguf", "w")];
    let now = snapshot(
        "c",
        vec![
            hub_file("zeta.UD-Q4_K_M.gguf", 1, "ud"),
            hub_file("zeta.Q8_0.gguf", 1, "q8"),
        ],
    );

    let refused = update_check(1, &records, &now, "Q4_K_M").unwrap_err();

    assert!(
        matches!(
            &refused,
            UpdateCheckError::Hub(HfPortError::QuantizationNotFound { quantization, .. })
                if quantization == "Q4_K_M"
        ),
        "{refused:?}"
    );
}

/// A stored label that differs from the repository's only in case is that
/// label.
#[test]
fn a_stored_label_is_found_whatever_its_case() {
    let records = [weights(0, "zeta.Q8_0.gguf", "q8")];
    let now = snapshot(
        "c",
        vec![
            hub_file("zeta.Q8_0.gguf", 1, "q8"),
            hub_file("zeta.Q4_K_M.gguf", 1, "q4"),
        ],
    );

    let check = update_check(1, &records, &now, "q8_0").unwrap();

    assert!(check.up_to_date, "{check:?}");
}

/// A file of the variant with no SHA-256 on the Hub cannot be compared, and
/// the check says so rather than guessing.
#[test]
fn a_file_the_hub_gives_no_sha256_is_refused() {
    let records = [weights(0, WEIGHTS, "w")];
    let now = snapshot("c", vec![undigested_file(WEIGHTS, 1)]);

    let refused = update_check(1, &records, &now, &label_of(&now)).unwrap_err();

    assert_eq!(refused.to_string(), no_sha256_refusal(WEIGHTS, REPO));
}

#[test]
fn the_line_names_each_count_that_is_not_zero() {
    assert_eq!(update_line(0, 0, 0), "Up to date");
    assert_eq!(update_line(1, 0, 0), "1 file changed");
    assert_eq!(update_line(2, 1, 1), "2 files changed, 1 added, 1 gone");
    assert_eq!(update_line(0, 1, 2), "1 file added, 2 gone");
    assert_eq!(update_line(0, 0, 3), "3 files gone");
}

/// Each kind's word is its name on the wire.
#[test]
fn each_kinds_word_is_its_wire_name() {
    for kind in [
        FileChangeKind::Changed,
        FileChangeKind::Added,
        FileChangeKind::Gone,
    ] {
        assert_eq!(serde_json::to_value(kind).unwrap(), kind.word());
    }
}

/// The fixture every surface's test reads checks as it says.
#[test]
fn the_shared_fixture_reads_its_line() {
    use crate::services::update_check_fixture as fixture;
    let snapshot = fixture::hub().repos[0].clone();

    let check = update_check(1, &fixture::records(1), &snapshot, fixture::LABEL).unwrap();

    assert_eq!(check.line, fixture::LINE);
    assert_eq!(
        changes(&check),
        [(FileChangeKind::Changed, fixture::CHANGED)]
    );
}
