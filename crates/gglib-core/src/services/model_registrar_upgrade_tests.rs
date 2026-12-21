//! A download registered into the row of a model the library holds: what is
//! read again, what its owner keeps, and a write that fails.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;

use super::*;
use crate::domain::{
    FileType, GgufCapabilities, GgufMetadata, HeadMetadata, ModelCapabilities, NewModel,
    TensorPayload, TensorTable,
};
use crate::ports::huggingface::fake_hub::FakeHub;
use crate::ports::{GgufParseError, NoopGgufParser, ResolvedFile};
use crate::services::memory_library_fixture::{MemoryLibrary, REFUSED_WRITE};

/// Reads every file as a `Q8_0` header over 8000 weights in 8500 bytes, with
/// the keys it holds.
#[derive(Default)]
struct Q8Parser(HashMap<String, String>);

impl GgufParserPort for Q8Parser {
    fn parse(&self, _path: &Path) -> Result<GgufMetadata, GgufParseError> {
        Ok(GgufMetadata {
            file_type: Some(FileType(7)),
            payload: Some(TensorPayload {
                bytes: 8_500,
                elements: 8_000,
            }),
            context_length: self
                .0
                .get("llama.context_length")
                .and_then(|length| length.parse().ok()),
            metadata: self.0.clone(),
            ..Default::default()
        })
    }

    fn detect_capabilities(&self, metadata: &GgufMetadata) -> GgufCapabilities {
        NoopGgufParser.detect_capabilities(metadata)
    }

    fn tensor_table(&self, path: &Path) -> Result<TensorTable, GgufParseError> {
        NoopGgufParser.tensor_table(path)
    }

    fn tensor_table_of_head(&self, head: &[u8]) -> Result<TensorTable, GgufParseError> {
        NoopGgufParser.tensor_table_of_head(head)
    }

    fn parse_head(&self, head: &[u8], file_name: &str) -> Result<HeadMetadata, GgufParseError> {
        NoopGgufParser.parse_head(head, file_name)
    }
}

/// A finished download of `model.gguf` as `path`, labelled `label`.
fn download(path: &str, label: &str) -> CompletedDownload {
    CompletedDownload {
        primary_path: PathBuf::from(path),
        all_paths: vec![PathBuf::from(path)],
        projector_path: None,
        components: vec![],
        variant_label: Some(label.to_owned()),
        repo_id: "test/model".to_owned(),
        commit_sha: "2".repeat(40),
        is_sharded: false,
        file_paths: None,
        hf_tags: vec!["from-the-hub".to_owned()],
        hf_file_entries: vec![ResolvedFile::stand_in("model.gguf", 7)],
    }
}

/// A library holding one model, its owner's name and tag on it.
async fn library() -> (Arc<MemoryLibrary>, ModelRegistrar) {
    let library = Arc::new(MemoryLibrary::default());
    let mut held = NewModel::new(
        "mine".to_owned(),
        PathBuf::from("/models/old.gguf"),
        Some(8.0),
        Utc::now(),
    );
    held.hf_repo_id = Some("test/model".to_owned());
    held.variant_label = Some("model-Q4_K_M".to_owned());
    held.file_type = Some(FileType(15));
    held.bits_per_weight = Some(4.5);
    held.tags = vec!["my-tag".to_owned()];
    library.insert(&held).await.unwrap();
    let registrar = ModelRegistrar::new(
        library.clone(),
        Arc::new(Q8Parser::default()),
        library.clone(),
    );
    (library, registrar)
}

/// An update's new files may be another quantization under the same name:
/// their header's type and bits replace the old ones and the label is the
/// repository's now. The model's id, name and tags are its owner's.
#[tokio::test]
async fn an_update_refreshes_what_the_files_say_and_keeps_what_the_owner_set() {
    let (library, registrar) = library().await;

    let updated = registrar
        .register_model(&download("/models/new.gguf", "Q8_0"), Some(1))
        .await
        .unwrap()
        .model;

    assert_eq!(library.models().len(), 1);
    assert_eq!((updated.id, updated.name.as_str()), (1, "mine"));
    assert_eq!(updated.tags, ["my-tag"]);
    assert_eq!(updated.param_count_b, Some(8.0));
    assert_eq!(updated.file_path, PathBuf::from("/models/new.gguf"));
    assert_eq!(updated.file_type, Some(FileType(7)));
    assert_eq!(updated.bits_per_weight, Some(8.5));
    assert_eq!(updated.variant_label.as_deref(), Some("Q8_0"));
    assert_eq!(updated.model_key, "hf:test/model#model");
}

/// Published settings are looked up for a new model alone: one in the
/// library has its own.
#[tokio::test]
async fn an_update_asks_for_no_published_settings() {
    let (_, registrar) = library().await;
    let hub = Arc::new(FakeHub::default());
    let registrar = registrar.with_hf_client(Arc::clone(&hub) as _);
    let download = download("/models/new.gguf", "Q8_0");

    registrar.register_model(&download, Some(1)).await.unwrap();
    assert!(hub.generation_configs_asked.lock().unwrap().is_empty());

    let mut other = download;
    other.hf_file_entries = vec![ResolvedFile::stand_in("other.gguf", 7)];
    registrar.register_model(&other, None).await.unwrap();
    assert!(!hub.generation_configs_asked.lock().unwrap().is_empty());
}

/// A model removed while its files were downloaded is not made again.
#[tokio::test]
async fn an_update_of_a_model_that_is_gone_registers_nothing() {
    let (library, registrar) = library().await;
    library.delete(1).await.unwrap();

    let refused = registrar
        .register_model(&download("/models/new.gguf", "Q8_0"), Some(1))
        .await;

    assert!(
        matches!(&refused, Err(RepositoryError::NotFound(_))),
        "{refused:?}"
    );
    assert!(library.models().is_empty());
}

/// A write that is refused is the registration's failure, and the model
/// stays as it was.
#[tokio::test]
async fn an_update_whose_write_is_refused_leaves_the_model_as_it_was() {
    let (library, registrar) = library().await;
    library.refuse_writes(true);

    let refused = registrar
        .register_model(&download("/models/new.gguf", "Q8_0"), Some(1))
        .await;

    assert!(
        matches!(&refused, Err(RepositoryError::Storage(why)) if why == REFUSED_WRITE),
        "{refused:?}"
    );
    assert_eq!(
        library.models()[0].file_path,
        PathBuf::from("/models/old.gguf")
    );
}

/// The header of a model trained on `context` tokens, with `template`.
fn header(template: &str, context: &str) -> HashMap<String, String> {
    [
        ("general.architecture", "llama"),
        ("tokenizer.chat_template", template),
        ("llama.context_length", context),
    ]
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .into()
}

/// The model of [`library`] as a download of a file with `old` for a header
/// left it, then given capabilities and a context length by hand, and
/// updated with a file whose header is `new`. Answers those two.
async fn updated_by_hand(
    old: HashMap<String, String>,
    new: HashMap<String, String>,
) -> (ModelCapabilities, Option<u64>) {
    let (library, _) = library().await;
    let mut model = library.models().remove(0);
    model.metadata = old;
    model.capabilities = BY_HAND;
    model.context_length = Some(4_096);
    library.update(&model).await.unwrap();
    let registrar = ModelRegistrar::new(library.clone(), Arc::new(Q8Parser(new)), library);

    let updated = registrar
        .register_model(&download("/models/new.gguf", "Q8_0"), Some(1))
        .await
        .unwrap()
        .model;
    (updated.capabilities, updated.context_length)
}

/// Capabilities no header here gives.
const BY_HAND: ModelCapabilities = ModelCapabilities::SUPPORTS_REASONING;

/// An update of files whose header says what the stored one says leaves the
/// capabilities and the context length as the owner set them.
#[tokio::test]
async fn what_the_owner_set_stays_while_the_header_says_the_same() {
    let same = header("{{ messages }}", "8192");

    let kept = updated_by_hand(same.clone(), same).await;

    assert_eq!(kept, (BY_HAND, Some(4_096)));
}

/// A new template is a reason to read the capabilities again, and a new
/// length to take it; neither is one for the other.
#[tokio::test]
async fn a_header_that_says_otherwise_is_read_again() {
    let old = header("{{ messages }}", "8192");

    let (capabilities, context) =
        updated_by_hand(old.clone(), header("{{ tools }}{{ messages }}", "8192")).await;
    assert_ne!(capabilities, BY_HAND);
    assert_eq!(context, Some(4_096));

    let longer = header("{{ messages }}", "16384");
    let (capabilities, context) = updated_by_hand(old, longer).await;
    assert_eq!((capabilities, context), (BY_HAND, Some(16_384)));
}
