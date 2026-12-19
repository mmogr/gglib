//! The Hub a library in a test asks, held in a [`FakeHub`].
//!
//! It answers a search with gglib-hf's recorded search page and holds
//! [`RECORDED_REPO`] as the recorded model info names it, its GGUF files
//! that repository's variants, each with [`chat_model`]'s head. It can also
//! hold files of a test's own, whose bytes a fake file server serves.

use std::fmt::Write as _;

use gglib_core::ports::HfRepoInfo;
use gglib_core::ports::huggingface::fake_hub::{FakeHub, hub_file, stand_in_sha256};
use gglib_core::ports::huggingface::variants_of;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::test_gguf::chat_model;

/// The Hub's answer to a search for `phi-4 mini`, as gglib-hf recorded it.
const SEARCH_PAGE: &str = include_str!("../../gglib-hf/src/search_fixture.json");

/// The model info of [`RECORDED_REPO`], as gglib-hf recorded it.
const MODEL_INFO: &str = include_str!("../../gglib-hf/src/model_info_fixture.json");

/// The repository the recorded model info is of.
pub(crate) const RECORDED_REPO: &str = "unsloth/Phi-4-mini-instruct-GGUF";

/// The trained context of the model the recorded repository holds, as its
/// recorded `gguf` block says, and as each head here says too.
pub(crate) const RECORDED_TRAINED_CTX: u32 = 131_072;

/// The size this Hub gives each recorded quantization, in bytes: the
/// recorded `Q2_K` file's own size, and the others near their files' sizes
/// on the Hub. The recording holds no sizes.
pub(crate) const RECORDED_SIZES: [(&str, u64); 8] = [
    ("Q2_K", 1_682_635_744),
    ("Q2_K_L", 1_745_000_000),
    ("Q3_K_M", 2_117_000_000),
    ("Q4_K_M", 2_491_000_000),
    ("Q5_K_M", 2_848_000_000),
    ("Q6_K", 3_155_000_000),
    ("Q8_0", 4_083_000_000),
    ("BF16", 7_680_694_592),
];

/// A file this Hub holds, which its file server serves.
pub(crate) struct HubFile {
    pub(crate) repo: String,
    pub(crate) path: String,
    pub(crate) bytes: Vec<u8>,
}

impl HubFile {
    /// The file's SHA-256, which the Hub gives as its LFS OID.
    pub(crate) fn digest(&self) -> String {
        Sha256::digest(&self.bytes)
            .iter()
            .fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            })
    }
}

/// The Hub a library in a test asks: the recorded search page and
/// [`RECORDED_REPO`], each of whose variants is one file at its size in
/// [`RECORDED_SIZES`] with [`chat_model`]'s head.
pub(crate) fn recorded_hub() -> FakeHub {
    let page: Vec<Value> = serde_json::from_str(SEARCH_PAGE).expect("the recording is JSON");
    let info: Value = serde_json::from_str(MODEL_INFO).expect("the recording is JSON");
    let paths: Vec<&str> = info["siblings"]
        .as_array()
        .expect("the recording lists files")
        .iter()
        .map(|sibling| sibling["rfilename"].as_str().expect("a file has a name"))
        .collect();
    let size_of = |label: &str| {
        RECORDED_SIZES
            .iter()
            .find(|(recorded, _)| *recorded == label)
            .map_or(0, |(_, size)| *size)
    };
    let mut hub = FakeHub::default()
        .searching(page.iter().map(summary).collect())
        .with_info(summary(&info));
    let head = chat_model("phi3", RECORDED_TRAINED_CTX).bytes();
    for variant in variants_of(paths.iter().map(|path| (*path, 0))) {
        for path in &variant.file_paths {
            let file = hub_file(path, size_of(&variant.label), &stand_in_sha256(path));
            hub = hub
                .with_repo(RECORDED_REPO, vec![file])
                .with_head(path, &head);
        }
    }
    hub
}

/// `hub` with `files` too, each in its repository with its bytes as its
/// head and its SHA-256 as its digest.
pub(crate) fn holding(hub: FakeHub, files: Vec<HubFile>) -> FakeHub {
    files.into_iter().fold(hub, |hub, file| {
        let held = hub_file(&file.path, file.bytes.len() as u64, &file.digest());
        hub.with_repo(&file.repo, vec![held])
            .with_head(&file.path, &file.bytes)
    })
}

/// A recorded repository's summary, read as gglib-hf reads it.
fn summary(recorded: &Value) -> HfRepoInfo {
    let model_id = recorded["id"]
        .as_str()
        .expect("a recording names its repository");
    HfRepoInfo {
        model_id: model_id.to_owned(),
        name: model_id.rsplit('/').next().unwrap_or(model_id).to_owned(),
        author: model_id.split('/').next().map(str::to_owned),
        downloads: recorded["downloads"].as_u64().unwrap_or(0),
        likes: recorded["likes"].as_u64().unwrap_or(0),
        parameters_b: recorded["gguf"]["total"].as_f64().map(|total| total / 1e9),
        description: None,
        last_modified: None,
        chat_template: None,
        architecture: recorded["gguf"]["architecture"].as_str().map(str::to_owned),
        context_length: recorded["gguf"]["context_length"].as_u64(),
        tags: Vec::new(),
        file_paths: Vec::new(),
    }
}
