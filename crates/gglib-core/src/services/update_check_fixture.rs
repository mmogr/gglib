//! One model whose repository changed one of its files, for the tests of
//! every surface that shows an update check: the Hub as it is now, the
//! model's row and records, and the line its check reads.

use std::path::Path;

use chrono::Utc;

use crate::domain::{ModelFile, ModelFileRole, NewModel, NewModelFile};
use crate::ports::huggingface::fake_hub::{FakeHub, hub_file, sha256_hex};

/// The repository the model came from.
pub const REPO: &str = "owner/zeta-GGUF";
/// The label the model was stored with.
pub const LABEL: &str = "zeta.Q8_0";
/// The shard the Hub still gives the recorded SHA-256.
pub const KEPT: &str = "zeta.Q8_0-00001-of-00002.gguf";
/// The shard the Hub gives another SHA-256.
pub const CHANGED: &str = "zeta.Q8_0-00002-of-00002.gguf";
/// What the model's update check reads.
pub const LINE: &str = "1 file changed";

/// The Hub holding [`REPO`] now: [`KEPT`] as recorded, [`CHANGED`] with a
/// new SHA-256.
#[must_use]
pub fn hub() -> FakeHub {
    FakeHub::repo(
        REPO,
        vec![
            hub_file(KEPT, 1, &sha256_hex(b"kept")),
            hub_file(CHANGED, 1, &sha256_hex(b"new")),
        ],
    )
}

/// The model's row, downloaded from [`REPO`] at [`LABEL`] into `dir`.
#[must_use]
pub fn model(dir: &Path) -> NewModel {
    let mut model = NewModel::new("zeta".to_owned(), dir.join(KEPT), Some(7.0), Utc::now());
    model.hf_repo_id = Some(REPO.to_owned());
    model.variant_label = Some(LABEL.to_owned());
    model
}

/// Model `model_id`'s records, as its download wrote them.
#[must_use]
pub fn records(model_id: i64) -> Vec<ModelFile> {
    new_records()
        .into_iter()
        .map(|file| file.of_model(model_id))
        .collect()
}

/// The model's records, to be written with its row.
#[must_use]
pub fn new_records() -> Vec<NewModelFile> {
    [(KEPT, "kept"), (CHANGED, "old")]
        .into_iter()
        .zip(0..)
        .map(|((path, sha256), index)| NewModelFile {
            file_index: index,
            file_path: path.to_owned(),
            role: ModelFileRole::Weights,
            size: 1,
            sha256: sha256_hex(sha256.as_bytes()),
        })
        .collect()
}
