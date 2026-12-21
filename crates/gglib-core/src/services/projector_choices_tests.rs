//! Tests for [`projector_choices`].

use std::path::Path;

use chrono::Utc;

use super::*;
use crate::domain::NewModel;
use crate::ports::{FirstBytesParser, ParsedPaths};

fn model(id: i64, weights: &Path, projector: Option<&Path>) -> Model {
    let mut new = NewModel::new(
        format!("m{id}"),
        weights.to_path_buf(),
        Some(7.0),
        Utc::now(),
    );
    new.projector_path = projector.map(Path::to_path_buf);
    Model::stored(id, &new)
}

/// The record of file `name` at `index`: a projector when it is named as
/// one, weights otherwise.
fn file(index: i32, name: &str) -> ModelFile {
    ModelFile {
        model_id: 3,
        file_index: index,
        file_path: name.to_owned(),
        role: if name.contains("mmproj") {
            ModelFileRole::Projector
        } else {
            ModelFileRole::Weights
        },
        size: 1,
        sha256: "0".repeat(64),
    }
}

/// The model-3 shape: weights and a projector stored as two files of one
/// model. The projector is offered by its absolute path; the weights are not.
#[test]
fn a_models_own_projector_file_is_offered_and_its_weights_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let dir = crate::paths::canonical(dir.path()).unwrap();
    let weights = dir.join("X.Q8_0.gguf");
    let projector = dir.join("X.mmproj-Q8_0.gguf");
    std::fs::write(&weights, b"weights").unwrap();
    std::fs::write(&projector, b"projector").unwrap();
    let files = [file(0, "X.Q8_0.gguf"), file(1, "X.mmproj-Q8_0.gguf")];
    let this = model(3, &weights, None);

    let choices = projector_choices(
        &this,
        &files,
        std::slice::from_ref(&this),
        &FirstBytesParser,
    );

    assert_eq!(choices, vec![projector]);
}

/// The weights are never read: only the model's other files have their
/// headers parsed.
#[test]
fn the_weights_file_is_never_parsed() {
    let dir = tempfile::tempdir().unwrap();
    let dir = crate::paths::canonical(dir.path()).unwrap();
    let weights = dir.join("X.Q8_0.gguf");
    let projector = dir.join("X.mmproj-Q8_0.gguf");
    std::fs::write(&weights, b"weights").unwrap();
    std::fs::write(&projector, b"projector").unwrap();
    let files = [file(0, "X.Q8_0.gguf"), file(1, "X.mmproj-Q8_0.gguf")];
    let this = model(3, &weights, None);
    let spy = ParsedPaths::default();

    let choices = projector_choices(&this, &files, &[], &spy);

    assert_eq!(choices, vec![projector.clone()]);
    assert_eq!(spy.parsed(), [projector]);
}

/// A row for a projector that was never fetched is not a choice: linking it
/// would be refused.
#[test]
fn an_own_projector_that_is_not_on_disk_is_not_offered() {
    let dir = tempfile::tempdir().unwrap();
    let weights = dir.path().join("X.Q8_0.gguf");
    std::fs::write(&weights, b"weights").unwrap();
    let this = model(3, &weights, None);

    let choices = projector_choices(
        &this,
        &[file(1, "X.mmproj-Q8_0.gguf")],
        &[],
        &FirstBytesParser,
    );

    assert!(choices.is_empty(), "{choices:?}");
}

/// A projector another model loads is offered to this one, and one that two
/// models share, or that is also this model's own file, is offered once.
#[test]
fn projectors_in_use_are_offered_each_once() {
    let dir = tempfile::tempdir().unwrap();
    let dir = crate::paths::canonical(dir.path()).unwrap();
    let weights = dir.join("X.Q8_0.gguf");
    let own = dir.join("X.mmproj-Q8_0.gguf");
    std::fs::write(&weights, b"weights").unwrap();
    std::fs::write(&own, b"projector").unwrap();
    let elsewhere = Path::new("/elsewhere/mmproj-F16.gguf");
    let this = model(3, &weights, Some(&own));
    let library = [
        this.clone(),
        model(1, Path::new("/a/a.gguf"), Some(elsewhere)),
        model(2, Path::new("/b/b.gguf"), Some(elsewhere)),
        model(4, Path::new("/c/c.gguf"), None),
    ];

    let choices = projector_choices(
        &this,
        &[file(1, "X.mmproj-Q8_0.gguf")],
        &library,
        &FirstBytesParser,
    );

    let mut expected = vec![elsewhere.to_path_buf(), own];
    expected.sort();
    assert_eq!(choices, expected);
}

/// An own file is offered when its record says it is the projector and its
/// header agrees, whatever its name; one recorded as weights is not, and
/// neither is one whose header is no projector's.
#[test]
fn an_own_file_is_offered_by_its_record_and_header_whatever_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let dir = crate::paths::canonical(dir.path()).unwrap();
    let weights = dir.join("X.Q8_0.gguf");
    let renamed = dir.join("vision-F16.gguf");
    let misnamed = dir.join("mmproj-Q4_K_M.gguf");
    std::fs::write(&weights, b"weights").unwrap();
    std::fs::write(&renamed, b"projector").unwrap();
    std::fs::write(&misnamed, b"weights").unwrap();
    let as_projector = |index, name| ModelFile {
        role: ModelFileRole::Projector,
        ..file(index, name)
    };
    let files = [
        file(0, "X.Q8_0.gguf"),
        as_projector(1, "vision-F16.gguf"),
        as_projector(2, "mmproj-Q4_K_M.gguf"),
    ];
    let this = model(3, &weights, None);

    let choices = projector_choices(&this, &files, &[], &FirstBytesParser);

    assert_eq!(choices, vec![renamed]);
}
