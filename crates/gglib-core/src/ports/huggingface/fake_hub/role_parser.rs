//! A parser that reads the heads [`super::FakeHub`] holds for its
//! projectors.

use std::path::Path;

use crate::domain::TensorTable;
use crate::download::GgufFileRole;
use crate::ports::{
    GgufCapabilities, GgufMetadata, GgufParseError, GgufParserPort, HeadMetadata, NoopGgufParser,
};

/// The head [`super::FakeHub::with_projector`] gives a projector, which
/// [`RoleParser`] reads as one.
pub const PROJECTOR_HEAD: &[u8] = b"projector";

/// Reads [`PROJECTOR_HEAD`] as a projector's whole header, and any other head
/// as a model's.
#[derive(Debug, Clone, Copy, Default)]
pub struct RoleParser;

impl GgufParserPort for RoleParser {
    fn parse(&self, path: &Path) -> Result<GgufMetadata, GgufParseError> {
        NoopGgufParser.parse(path)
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
    fn parse_head(&self, head: &[u8], _file_name: &str) -> Result<HeadMetadata, GgufParseError> {
        let role = if head == PROJECTOR_HEAD {
            GgufFileRole::Projector
        } else {
            GgufFileRole::Weights
        };
        Ok(HeadMetadata {
            complete: true,
            role: Some(role),
            ..HeadMetadata::default()
        })
    }
}
