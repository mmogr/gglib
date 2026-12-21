//! `gglib model add --reimport` of a downloaded model: the header is read
//! again into the model's own row.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;

use super::{ImportMode, ModelService};
use crate::domain::gguf::{CapabilityFlags, GgufCapabilities, GgufMetadata, HeadMetadata};
use crate::domain::{ModelFileRole, ModelRecords, NewModel, NewModelFile, TensorTable};
use crate::ports::{GgufParseError, GgufParserPort, ModelRepository, NoopGgufParser};
use crate::services::memory_library_fixture::MemoryLibrary;

/// Reads every header as a code model's.
struct CodeParser;

impl GgufParserPort for CodeParser {
    fn parse(&self, path: &Path) -> Result<GgufMetadata, GgufParseError> {
        NoopGgufParser.parse(path)
    }
    fn detect_capabilities(&self, _metadata: &GgufMetadata) -> GgufCapabilities {
        GgufCapabilities {
            flags: CapabilityFlags::CODE,
        }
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

/// The row keeps every tag its owner set and gains the detected one it
/// lacks; it stays one row, of the repository and files it was downloaded
/// as.
#[tokio::test]
async fn a_reread_adds_the_detected_tags_and_removes_none() {
    let dir = tempfile::tempdir().unwrap();
    let path: PathBuf = dir.path().join("zeta.Q8_0.gguf");
    std::fs::write(&path, b"weights").unwrap();
    let library = Arc::new(MemoryLibrary::default());
    let mut model = NewModel::new("zeta".to_owned(), path.clone(), None, Utc::now());
    model.hf_repo_id = Some("owner/zeta-GGUF".to_owned());
    model.variant_label = Some("Q8_0".to_owned());
    model.tags = vec!["mine".to_owned()];
    let records = ModelRecords {
        files: vec![NewModelFile {
            file_index: 0,
            file_path: "zeta.Q8_0.gguf".to_owned(),
            role: ModelFileRole::Weights,
            size: 7,
            sha256: "0".repeat(64),
        }],
        ..ModelRecords::default()
    };
    let held = library.store(&model, None, Some(&records)).await.unwrap();

    let reread = ModelService::new(library.clone())
        .import_from_file(&path, &CodeParser, None, ImportMode::Refresh)
        .await
        .unwrap();

    assert_eq!(reread.id, held.id);
    assert_eq!(reread.tags, ["mine", "code"]);
    assert_eq!(library.models()[0].tags, ["mine", "code"]);
    assert_eq!(library.models().len(), 1);
    assert_eq!(library.models()[0].model_key, held.model_key);
    assert_eq!(library.records().len(), 1);
}
