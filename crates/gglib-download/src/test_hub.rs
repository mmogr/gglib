//! A repository held in memory as its list of GGUF files, for tests of what
//! is resolved and queued from it.

use std::path::Path;
use std::sync::Mutex;

use async_trait::async_trait;
use gglib_core::domain::{ImageFamily, TensorInfo, TensorTable, WeightsFormat};
use gglib_core::download::GgufFileRole;
use gglib_core::ports::huggingface::fake_hub::{PROJECTOR_HEAD, RoleParser};
use gglib_core::ports::huggingface::{
    HfClientPort, HfFileInfo, HfPortError, HfPortResult, HfQuantInfo, HfRepoInfo, HfSearchOptions,
    HfSearchResult, match_variant, variants_of,
};
use gglib_core::ports::{
    GgufCapabilities, GgufMetadata, GgufParseError, GgufParserPort, HeadMetadata,
};

/// One repository, whose files are grouped and labelled into variants as
/// the Hub's listing is. A file named with `mmproj` holds a projector's
/// header, [`PROJECTOR_HEAD`], one named with `dflash` a draft's,
/// [`DRAFT_HEAD`], and any other a model's; a variant's role is what its
/// first file's header says, listed with it unless
/// [`RepoHub::roles_unlisted`]. A file's OID is `oid-<path>`.
///
/// An image repository's weights also have a head, which
/// [`ImageHeadParser`] reads as the family's tensor table, and its family's
/// companions are listed in their own repositories, each at `size` bytes.
/// Every repository id asked answers the same files.
pub(crate) struct RepoHub {
    files: Vec<HfFileInfo>,
    /// The head every weights file has, when the repository is an image
    /// model's.
    head: Option<Vec<u8>>,
    /// Files of other repositories, looked up by path.
    elsewhere: Vec<(String, HfFileInfo)>,
    /// Each head read asked of it, as repository and path, oldest first.
    pub(crate) heads_asked: Mutex<Vec<(String, String)>>,
    /// Whether the listing gives each variant's role; without it, each is
    /// read from its head, as the Hub's listing leaves them.
    roles_listed: bool,
    /// Every head read is refused for the Hub's rate limit.
    heads_limited: bool,
}

/// The head [`RepoHub`] gives a draft's file, which [`ImageHeadParser`]
/// reads as a draft's whole header.
pub(crate) const DRAFT_HEAD: &[u8] = b"draft";

impl RepoHub {
    /// A repository holding `files`, each a path and a size.
    pub(crate) fn new(files: &[(&str, u64)]) -> Self {
        let files = files
            .iter()
            .map(|(path, size)| HfFileInfo {
                path: (*path).to_string(),
                size: *size,
                is_gguf: true,
                oid: Some(format!("oid-{path}")),
            })
            .collect();
        Self {
            files,
            head: None,
            elsewhere: Vec::new(),
            heads_asked: Mutex::new(Vec::new()),
            roles_listed: true,
            heads_limited: false,
        }
    }

    /// This repository listed as the Hub lists it: with no variant's role,
    /// each read from the head of its first file.
    pub(crate) fn roles_unlisted(self) -> Self {
        Self {
            roles_listed: false,
            ..self
        }
    }

    /// This repository with every head read refused for the Hub's rate
    /// limit, its file allowance spent for two minutes.
    pub(crate) fn heads_limited(self) -> Self {
        Self {
            heads_limited: true,
            ..self
        }
    }

    /// A repository of `family`'s weights `files`, whose companions are
    /// listed in their own repositories at `companion_size` bytes each.
    pub(crate) fn image(family: ImageFamily, files: &[(&str, u64)], companion_size: u64) -> Self {
        let elsewhere = family
            .recipe()
            .components
            .iter()
            .map(|spec| {
                let file = HfFileInfo {
                    path: spec.path.to_string(),
                    size: companion_size,
                    is_gguf: Path::new(spec.path)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf")),
                    oid: Some(format!("oid-{}", spec.path)),
                };
                (spec.repo.to_string(), file)
            })
            .collect();
        Self {
            head: Some(family.as_str().as_bytes().to_vec()),
            elsewhere,
            ..Self::new(files)
        }
    }

    /// The repository's variants, each with the role its first file's
    /// header says while roles are listed.
    fn variants(&self) -> Vec<HfQuantInfo> {
        let mut variants = variants_of(self.files.iter().map(|f| (f.path.as_str(), f.size)));
        if !self.roles_listed {
            return variants;
        }
        for variant in &mut variants {
            variant.role = variant.file_paths.first().map(|first| {
                if holds_a_projector(first) {
                    GgufFileRole::Projector
                } else if holds_a_draft(first) {
                    GgufFileRole::Sidecar
                } else {
                    GgufFileRole::Weights
                }
            });
        }
        variants
    }
}

/// Whether the file at `path` holds a projector's header in this fake: a
/// test names its projectors with `mmproj`, as uploaders do. This is the
/// fake's own data, standing in for the bytes of the file; what is under
/// test reads the header [`RepoHub`] serves for it.
fn holds_a_projector(path: &str) -> bool {
    path.contains("mmproj")
}

/// Whether the file at `path` holds a draft's header in this fake: a test
/// names its drafts with `dflash`, as the fake's own data, in the way of
/// [`holds_a_projector`].
fn holds_a_draft(path: &str) -> bool {
    path.contains("dflash")
}

#[async_trait]
impl HfClientPort for RepoHub {
    async fn list_quantizations(&self, _model_id: &str) -> HfPortResult<Vec<HfQuantInfo>> {
        Ok(self.variants())
    }

    async fn get_quantization_files(
        &self,
        model_id: &str,
        quantization: &str,
    ) -> HfPortResult<Vec<HfFileInfo>> {
        let variants = self.variants();
        let chosen = match_variant(&variants, quantization).ok();
        let Some(variant) = chosen else {
            return Err(HfPortError::QuantizationNotFound {
                model_id: model_id.to_string(),
                quantization: quantization.to_string(),
            });
        };
        Ok(variant
            .file_paths
            .iter()
            .filter_map(|path| self.files.iter().find(|f| &f.path == path).cloned())
            .collect())
    }

    async fn search(&self, _options: &HfSearchOptions) -> HfPortResult<HfSearchResult> {
        unimplemented!("a file list is all this hub answers")
    }
    async fn list_gguf_files(&self, _model_id: &str) -> HfPortResult<Vec<HfFileInfo>> {
        Ok(self.files.clone())
    }
    async fn get_commit_sha(&self, _model_id: &str) -> HfPortResult<String> {
        unimplemented!("a file list is all this hub answers")
    }
    /// The repository's card is not held: a registration goes on without
    /// its tags.
    async fn get_model_info(&self, model_id: &str) -> HfPortResult<HfRepoInfo> {
        Err(HfPortError::ModelNotFound {
            model_id: model_id.to_string(),
        })
    }
    /// [`PROJECTOR_HEAD`] for a file holding a projector, [`DRAFT_HEAD`]
    /// for one holding a draft, an image repository's head for any other of
    /// its files, and no head for any other file. Every read is refused for
    /// the rate limit when heads are limited.
    async fn read_head(
        &self,
        model_id: &str,
        path: &str,
        _max_bytes: u64,
    ) -> HfPortResult<Vec<u8>> {
        let mut asked = self.heads_asked.lock().unwrap();
        asked.push((model_id.to_string(), path.to_string()));
        drop(asked);
        if self.heads_limited {
            return Err(HfPortError::RateLimited {
                bucket: gglib_core::hub_limit::HubBucket::Resolvers,
                resets_in: std::time::Duration::from_mins(2),
            });
        }
        let known = self.files.iter().any(|file| file.path == path);
        if known && holds_a_projector(path) {
            return Ok(PROJECTOR_HEAD.to_vec());
        }
        if known && holds_a_draft(path) {
            return Ok(DRAFT_HEAD.to_vec());
        }
        self.head
            .clone()
            .filter(|_| known)
            .ok_or_else(|| HfPortError::FileNotFound {
                model_id: model_id.to_string(),
                path: path.to_string(),
            })
    }
    async fn file_at(&self, model_id: &str, path: &str) -> HfPortResult<Option<HfFileInfo>> {
        Ok(self
            .elsewhere
            .iter()
            .find(|(repo, file)| repo == model_id && file.path == path)
            .map(|(_, file)| file.clone()))
    }
}

/// Reads a head that names a family, as [`RepoHub::image`] gives one, as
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
