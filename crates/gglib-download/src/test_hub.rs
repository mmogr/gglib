//! Repositories held in a [`FakeHub`], for tests of what is resolved and
//! queued from them.

use std::path::Path;

use gglib_core::domain::{ImageFamily, TensorInfo, TensorTable, WeightsFormat};
use gglib_core::download::GgufFileRole;
use gglib_core::ports::huggingface::fake_hub::{
    FakeHub, PROJECTOR_HEAD, RoleParser, hub_file, stand_in_sha256,
};
use gglib_core::ports::{
    GgufCapabilities, GgufMetadata, GgufParseError, GgufParserPort, HeadMetadata,
};

/// The head [`repo_hub`] gives a draft's file, which [`ImageHeadParser`]
/// reads as a draft's whole header.
pub(crate) const DRAFT_HEAD: &[u8] = b"draft";

/// A Hub holding repository `repo` of `files`, each a path and a size,
/// with [`stand_in_sha256`] as its digest.
///
/// A file named with `mmproj` has a projector's head, [`PROJECTOR_HEAD`],
/// and one named with `dflash` a draft's, [`DRAFT_HEAD`]: a test names
/// them as uploaders do, and what is under test reads the head. Any other
/// file has no head.
pub(crate) fn repo_hub(repo: &str, files: &[(&str, u64)]) -> FakeHub {
    let held = files
        .iter()
        .map(|(path, size)| hub_file(path, *size, &stand_in_sha256(path)))
        .collect();
    files
        .iter()
        .fold(FakeHub::repo(repo, held), |hub, (path, _)| {
            if path.contains("mmproj") {
                hub.with_head(path, PROJECTOR_HEAD)
            } else if path.contains("dflash") {
                hub.with_head(path, DRAFT_HEAD)
            } else {
                hub
            }
        })
}

/// A Hub holding repository `repo` of `family`'s weights `files`, as
/// [`repo_hub`], each weights file's head naming the family, and the
/// family's companions in their own repositories at `companion_size` bytes
/// each.
pub(crate) fn image_hub(
    repo: &str,
    family: ImageFamily,
    files: &[(&str, u64)],
    companion_size: u64,
) -> FakeHub {
    let named = family.as_str().as_bytes();
    let hub = files
        .iter()
        .filter(|(path, _)| !path.contains("mmproj") && !path.contains("dflash"))
        .fold(repo_hub(repo, files), |hub, (path, _)| {
            hub.with_head(path, named)
        });
    family.recipe().components.iter().fold(hub, |hub, spec| {
        let file = hub_file(spec.path, companion_size, &stand_in_sha256(spec.path));
        hub.with_repo(spec.repo, vec![file])
    })
}

/// Reads a head that names a family, as [`image_hub`] gives one, as
/// the smallest tensor table that family is sniffed from, and any other head
/// as a chat model's, whose metadata runs past it. It reads no file.
pub(crate) struct ImageHeadParser;

/// A tensor of `shape`, outermost first.
fn tensor(name: &str, shape: &[u64]) -> TensorInfo {
    TensorInfo {
        name: name.to_string(),
        shape: shape.to_vec(),
    }
}

/// The smallest table `family` is sniffed from.
fn table_of(family: ImageFamily) -> TensorTable {
    let tensors = match family {
        ImageFamily::Flux1 => vec![
            tensor("double_blocks.0.img_attn.qkv.weight", &[9216, 3072]),
            tensor("single_blocks.0.linear1.weight", &[21504, 3072]),
            tensor("img_in.weight", &[3072, 64]),
            tensor("txt_in.weight", &[3072, 4096]),
        ],
        ImageFamily::Sdxl => vec![
            tensor(
                "model.diffusion_model.input_blocks.0.0.weight",
                &[320, 4, 3, 3],
            ),
            tensor("conditioner.embedders.1.model.ln_final.weight", &[1280]),
            tensor("model.diffusion_model.middle_block.1.norm.weight", &[1280]),
            tensor(
                "model.diffusion_model.output_blocks.3.1.transformer_blocks.1.attn1.to_k.weight",
                &[1280, 1280],
            ),
        ],
        ImageFamily::QwenImage21 => vec![
            tensor("txt_in.text_norm.weight", &[4096]),
            tensor("img_in.weight", &[4096, 64]),
        ],
        ImageFamily::ZImage => vec![
            tensor("cap_embedder.0.weight", &[2560]),
            tensor("cap_embedder.1.weight", &[3840, 2560]),
            tensor("x_embedder.weight", &[3840, 64]),
        ],
        ImageFamily::Flux3Klein => vec![
            tensor("emb_in.image.weight", &[3072, 128]),
            tensor("txt_in.weight", &[3072, 20480]),
            tensor("txt_mode_blocks.0.q_proj.weight", &[3072, 3072]),
        ],
        ImageFamily::Flux2Klein => vec![
            tensor("double_stream_modulation_img.lin.weight", &[18432, 3072]),
            tensor("img_in.weight", &[3072, 128]),
            tensor("txt_in.weight", &[3072, 7680]),
        ],
    };
    TensorTable {
        format: WeightsFormat::Gguf,
        architecture: None,
        tensors,
    }
}

impl GgufParserPort for ImageHeadParser {
    fn parse(&self, _file_path: &Path) -> Result<GgufMetadata, GgufParseError> {
        unimplemented!("only heads are read here")
    }
    fn detect_capabilities(&self, _metadata: &GgufMetadata) -> GgufCapabilities {
        GgufCapabilities::empty()
    }
    fn tensor_table(&self, _path: &Path) -> Result<TensorTable, GgufParseError> {
        unimplemented!("only heads are read here")
    }
    fn tensor_table_of_head(&self, head: &[u8]) -> Result<TensorTable, GgufParseError> {
        let named = std::str::from_utf8(head)
            .ok()
            .and_then(|name| name.parse().ok());
        let table = named.map(table_of).ok_or_else(|| {
            GgufParseError::Io("failed to fill whole buffer: the head ended".to_string())
        })?;
        debug_assert_eq!(ImageFamily::sniff(&table), named);
        Ok(table)
    }

    /// A projector's head is its whole header, as [`RoleParser`] reads it;
    /// [`DRAFT_HEAD`] is a draft's whole header; a head that names a family
    /// holds an image model's whole header, which states no type; any other
    /// is no GGUF header.
    fn parse_head(&self, head: &[u8], file_name: &str) -> Result<HeadMetadata, GgufParseError> {
        if head == PROJECTOR_HEAD {
            return RoleParser.parse_head(head, file_name);
        }
        if head == DRAFT_HEAD {
            return Ok(HeadMetadata {
                complete: true,
                role: Some(GgufFileRole::Sidecar),
                ..HeadMetadata::default()
            });
        }
        self.tensor_table_of_head(head)?;
        Ok(HeadMetadata {
            complete: true,
            role: Some(GgufFileRole::Weights),
            ..HeadMetadata::default()
        })
    }
}
