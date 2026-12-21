//! Tests for [`super::HubVariants`]: what is read from the Hub, and when.

use std::collections::HashMap;
use std::path::Path;

use gglib_core::domain::{FileType, TensorInfo, TensorTable, WeightsFormat};
use gglib_core::download::{
    Contender, Fit, FitJudge, GgufFileRole, Pick, PickReason, VariantReader, pick_variant,
};
use gglib_core::ports::huggingface::SNIFF_HEAD_BYTES;
use gglib_core::ports::huggingface::fake_hub::FakeHub;
use gglib_core::ports::{
    GgufCapabilities, GgufMetadata, GgufParseError, GgufParserPort, HeadMetadata,
};

use super::{HEAD_BYTES, HubReader, HubVariants};

const MIB: u64 = 1 << 20;

/// A file every read of which the Hub's rate limit refuses.
const LIMITED: &str = "limited.gguf";
const Q8_0: FileType = FileType(7);

/// The most of a file's head any read here asks for.
const LONGEST_READ: u64 = 32 * MIB;

/// One file: its length, where its metadata ends, and where its tensor
/// table ends when it is an image model's.
#[derive(Clone, Copy)]
struct File {
    len: u64,
    metadata_ends: u64,
    image_table_ends: Option<u64>,
    /// Its whole header says it is a draft.
    sidecar: bool,
}

/// Files by path.
struct Files(HashMap<&'static str, File>);

/// A Hub whose files at `files` each have a head of zeros as long as the
/// file, up to [`LONGEST_READ`], led by its own path so the parser can look
/// it up, and whose [`LIMITED`] file's every read is refused for the rate
/// limit; with the files, for [`Parser`].
fn hub(files: &[(&'static str, File)]) -> (FakeHub, Files) {
    let mut hub = FakeHub::default();
    for (path, file) in files {
        let mut head = vec![0; usize::try_from(file.len.min(LONGEST_READ)).unwrap()];
        head[..path.len()].copy_from_slice(path.as_bytes());
        hub = hub.with_head(path, &head);
    }
    hub.limited_heads.push(LIMITED.to_owned());
    (hub, Files(files.iter().copied().collect()))
}

/// Every head read `hub` was asked, as path and length, oldest first.
fn reads(hub: &FakeHub) -> Vec<(String, u64)> {
    let asked = hub.heads_asked.lock().unwrap();
    asked
        .iter()
        .map(|(_, path, revision, len)| {
            assert_eq!(revision, AT, "every head is read at the listing's commit");
            (path.clone(), *len)
        })
        .collect()
}

/// Reads a head as [`hub`] serves it: whole metadata once it reaches
/// `metadata_ends`, an image's tensor table once it reaches
/// `image_table_ends`.
struct Parser<'a>(&'a Files);

impl Parser<'_> {
    fn file(&self, head: &[u8]) -> File {
        let end = head.iter().position(|&b| b == 0).unwrap_or(head.len());
        self.0.0[std::str::from_utf8(&head[..end]).unwrap()]
    }
}

impl GgufParserPort for Parser<'_> {
    fn parse(&self, _file_path: &Path) -> Result<GgufMetadata, GgufParseError> {
        unimplemented!()
    }
    fn detect_capabilities(&self, _metadata: &GgufMetadata) -> GgufCapabilities {
        GgufCapabilities::empty()
    }
    fn tensor_table(&self, _path: &Path) -> Result<TensorTable, GgufParseError> {
        unimplemented!()
    }
    fn tensor_table_of_head(&self, head: &[u8]) -> Result<TensorTable, GgufParseError> {
        let file = self.file(head);
        let tensors = match file.image_table_ends {
            Some(end) if head.len() as u64 >= end => flux_tensors(),
            Some(_) => return Err(GgufParseError::Io("the head ended".to_owned())),
            None => Vec::new(),
        };
        Ok(TensorTable {
            format: WeightsFormat::Gguf,
            architecture: None,
            tensors,
        })
    }
    fn parse_head(&self, head: &[u8], _file_name: &str) -> Result<HeadMetadata, GgufParseError> {
        let file = self.file(head);
        let complete = head.len() as u64 >= file.metadata_ends;
        let role = if file.sidecar {
            GgufFileRole::Sidecar
        } else {
            GgufFileRole::Weights
        };
        Ok(HeadMetadata {
            metadata: GgufMetadata {
                file_type: complete.then_some(Q8_0),
                context_length: complete.then_some(40_960),
                role,
                ..GgufMetadata::default()
            },
            complete,
            role: complete.then_some(role),
            ..HeadMetadata::default()
        })
    }
}

/// The smallest table FLUX.1 is sniffed from.
fn flux_tensors() -> Vec<TensorInfo> {
    let tensor = |name: &str, shape: &[u64]| TensorInfo {
        name: name.to_owned(),
        shape: shape.to_vec(),
    };
    vec![
        tensor("double_blocks.0.img_attn.qkv.weight", &[9216, 3072]),
        tensor("single_blocks.0.linear1.weight", &[21504, 3072]),
        tensor("img_in.weight", &[3072, 64]),
        tensor("txt_in.weight", &[3072, 4096]),
    ]
}

const CHAT: File = File {
    len: 8_000 * MIB,
    metadata_ends: 12 * MIB,
    image_table_ends: None,
    sidecar: false,
};

/// The commit the repository's variants were listed at.
const AT: &str = "89abcdef0123456789abcdef0123456789abcdef";

fn variants<'a>(hub: &'a FakeHub, parser: &'a Parser<'a>, paths: &[&str]) -> HubVariants<'a> {
    HubVariants::new(
        hub,
        parser,
        "owner/repo",
        AT,
        paths.iter().map(|path| (*path).to_owned()).collect(),
    )
}

#[tokio::test]
async fn a_chat_models_head_is_one_read_and_is_read_once() {
    let (hub, files) = hub(&[("chat.gguf", CHAT)]);
    let parser = Parser(&files);
    let reader = variants(&hub, &parser, &["chat.gguf"]);

    let head = reader.head(0).await.unwrap();
    reader.head(0).await.unwrap();

    assert!(!head.head.complete);
    assert!(!head.image);
    assert_eq!(reads(&hub), [("chat.gguf".to_owned(), HEAD_BYTES)]);
}

#[tokio::test]
async fn an_image_model_whose_table_ends_in_its_head_is_known_from_it() {
    let flux = File {
        len: 12_000 * MIB,
        metadata_ends: 1024,
        image_table_ends: Some(50_000),
        sidecar: false,
    };
    let (hub, files) = hub(&[("flux.gguf", flux)]);
    let parser = Parser(&files);
    let reader = variants(&hub, &parser, &["flux.gguf"]);

    assert!(reader.head(0).await.unwrap().image);
    assert_eq!(reads(&hub), [("flux.gguf".to_owned(), HEAD_BYTES)]);
}

#[tokio::test]
async fn an_image_model_whose_table_runs_past_its_head_is_read_further() {
    let flux = File {
        len: 12_000 * MIB,
        metadata_ends: 1024,
        image_table_ends: Some(200_000),
        sidecar: false,
    };
    let (hub, files) = hub(&[("flux.gguf", flux)]);
    let parser = Parser(&files);
    let reader = variants(&hub, &parser, &["flux.gguf"]);

    assert!(reader.head(0).await.unwrap().image);
    assert_eq!(
        reads(&hub),
        [
            ("flux.gguf".to_owned(), HEAD_BYTES),
            ("flux.gguf".to_owned(), SNIFF_HEAD_BYTES)
        ]
    );
}

#[tokio::test]
async fn a_whole_header_is_read_in_steps_until_one_holds_it() {
    let (hub, files) = hub(&[("chat.gguf", CHAT)]);
    let parser = Parser(&files);
    let reader = variants(&hub, &parser, &["chat.gguf"]);

    let header = reader.header(0).await.unwrap();

    assert_eq!(header.file_type, Some(Q8_0));
    let sizes: Vec<u64> = reads(&hub).into_iter().map(|(_, size)| size).collect();
    assert_eq!(sizes, [MIB, 8 * MIB, 32 * MIB]);
}

#[tokio::test]
async fn a_file_shorter_than_a_read_is_read_once() {
    let small = File {
        len: 300_000,
        metadata_ends: 400_000,
        image_table_ends: None,
        sidecar: false,
    };
    let (hub, files) = hub(&[("small.gguf", small)]);
    let parser = Parser(&files);
    let reader = variants(&hub, &parser, &["small.gguf"]);

    reader.header(0).await.unwrap();

    assert_eq!(reads(&hub), [("small.gguf".to_owned(), MIB)]);
}

#[tokio::test]
async fn a_file_that_cannot_be_read_has_no_head_and_no_header() {
    let (hub, files) = hub(&[]);
    let parser = Parser(&files);
    let reader = variants(&hub, &parser, &["gone.gguf"]);

    assert!(reader.head(0).await.is_none());
    assert!(reader.header(0).await.is_none());
    assert!(reader.head(1).await.is_none());
    assert_eq!(reader.limited(), None, "a file not there is no rate limit");
}

/// A read the Hub's rate limit refused reads as nothing to the pick, and
/// the reader keeps the limit for the caller, so a pick made without the
/// read is not taken.
#[tokio::test]
async fn a_rate_limited_read_is_kept_for_the_caller() {
    let (hub, files) = hub(&[("chat.gguf", CHAT)]);
    let parser = Parser(&files);
    let reader = variants(&hub, &parser, &["chat.gguf", LIMITED]);

    assert!(reader.head(0).await.is_some());
    assert_eq!(reader.limited(), None);
    assert!(reader.head(1).await.is_none());

    let kept = reader.limited().expect("the limit is kept");
    assert_eq!(
        kept.hub_limit(),
        Some((
            gglib_core::hub_limit::HubBucket::Resolvers,
            std::time::Duration::from_secs(134)
        ))
    );
}

/// Fits whatever is at most its bytes, once the trained context is read.
struct AtMost(u64);

impl FitJudge for AtMost {
    fn fit(&self, metadata: &GgufMetadata, _image: bool, weights_bytes: u64) -> Fit {
        match metadata.context_length {
            None => Fit::CannotTell,
            Some(_) if weights_bytes <= self.0 => Fit::Fits,
            Some(_) => Fit::DoesNotFit,
        }
    }
    fn weights_fit(&self, weights_bytes: u64) -> bool {
        weights_bytes <= self.0
    }
}

/// The `FastMTP-32K` draft `HauhauCS` ships writes its tokenizer first: the
/// keys that make it a draft are 4.8 MB in, so its head settles nothing and
/// the listing takes it for a model. Its whole header is read before it is
/// taken, whether it fits or is the smallest, and it never is.
#[tokio::test]
async fn a_draft_whose_keys_lie_past_its_head_is_never_taken() {
    const GB: u64 = 1 << 30;
    let file = |len, sidecar| File {
        len,
        metadata_ends: 11 * MIB,
        image_table_ends: None,
        sidecar,
    };
    let (hub, files) = hub(&[
        ("FastMTP-32K.gguf", file(2 * GB, true)),
        ("Q4_K_P.gguf", file(17 * GB, false)),
        ("Q8_0.gguf", file(28 * GB, false)),
    ]);
    let parser = Parser(&files);
    let paths = ["FastMTP-32K.gguf", "Q4_K_P.gguf", "Q8_0.gguf"];
    let contenders: Vec<Contender> = [2 * GB, 17 * GB, 28 * GB]
        .into_iter()
        .map(|size| Contender { size, role: None })
        .collect();

    // The draft alone fits, then nothing does: either way the smallest
    // model is taken.
    for limit in [5 * GB, GB] {
        let reader = variants(&hub, &parser, &paths);
        let picked = pick_variant(&contenders, &reader, Some(&AtMost(limit)))
            .await
            .unwrap();
        assert_eq!(
            picked,
            Pick {
                index: 1,
                reason: PickReason::NoneFits
            },
            "at {limit}"
        );
    }
}
