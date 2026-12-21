//! The Hubs the tests of `model search` and `model browse` ask: each
//! answers every search with the hits it holds, and keeps what each search
//! asked.

use std::path::Path;
use std::sync::Arc;

use gglib_core::ports::huggingface::fake_hub::FakeHub;
use gglib_core::ports::{HfClientPort, HfModelKind, HfRepoInfo, HfSortField};

use crate::bootstrap::{CliContext, test_context};

/// A context over an empty library in `dir`, whose Hub is `hub`.
pub(super) async fn context(dir: &Path, hub: &Arc<FakeHub>) -> CliContext {
    gglib_core::paths::isolate_data_root();
    let mut ctx = test_context(dir).await;
    ctx.hf_client = Arc::clone(hub) as Arc<dyn HfClientPort>;
    ctx
}

/// The rule under a listing's heading.
pub(super) const RULE: &str =
    "────────────────────────────────────────────────────────────────────────────────";

/// `lines`, each ended.
pub(super) fn text(lines: &[&str]) -> String {
    lines.join("\n") + "\n"
}

/// What a search asked the Hub: the query, the limit and the order, and
/// whether it left the page, the direction and the size bounds alone.
pub(super) type Asked = (Option<String>, u32, HfSortField, bool);

fn hit(id: &str, downloads: u64, likes: u64, description: Option<&str>) -> HfRepoInfo {
    HfRepoInfo {
        model_id: id.to_string(),
        name: id.rsplit('/').next().unwrap_or(id).to_string(),
        author: id.split('/').next().map(str::to_string),
        downloads,
        likes,
        parameters_b: Some(3.836_021_856),
        description: description.map(str::to_string),
        last_modified: None,
        chat_template: None,
        architecture: None,
        context_length: None,
        tags: vec![],
        file_paths: files(id),
    }
}

/// The three hits of the search recorded in `gglib-hf`'s
/// `search_fixture.json`, as `gglib-hf` reads them. The first lists two
/// quantizations, the second none, and the third's files cannot be listed.
pub(super) fn recorded() -> FakeHub {
    holding(vec![
        hit("MaziyarPanahi/Phi-4-mini-instruct-GGUF", 139_847, 16, None),
        hit("unsloth/Phi-4-mini-instruct-GGUF", 117_114, 153, None),
        hit(
            "bartowski/microsoft_Phi-4-mini-instruct-GGUF",
            75_435,
            47,
            None,
        ),
    ])
}

/// Four hits with descriptions, which the Hub's search does not send
/// today: one of 120 letters, one of 120 two-byte letters, a short one
/// under an ID that names no model family, and an empty one.
pub(super) fn described() -> FakeHub {
    holding(vec![
        hit("owner/described-GGUF", 1_234_567, 9, Some(&"d".repeat(120))),
        hit("owner/accented-GGUF", 999, 0, Some(&"é".repeat(120))),
        hit("owner/plain-phi", 1_000, 2, Some("short")),
        hit("owner/empty-GGUF", 12, 3, Some("")),
    ])
}

/// One hit whose repository holds two quants, one spelt `Q6_k`, beside
/// a projector and an importance matrix.
pub(super) fn vision() -> FakeHub {
    holding(vec![hit("owner/vision-GGUF", 5, 1, None)])
}

/// `count` hits, named by their number.
pub(super) fn numbered(count: u64) -> FakeHub {
    holding(
        (1..=count)
            .map(|n| hit(&format!("o/n{n}"), n, n, None))
            .collect(),
    )
}

/// A Hub whose every search answers `hits`.
pub(super) fn holding(hits: Vec<HfRepoInfo>) -> FakeHub {
    FakeHub::default().searching(hits)
}

/// A Hub that refuses every search for the rate limit.
pub(super) fn limited() -> FakeHub {
    FakeHub::default().api_limited()
}

/// Every search `hub` was asked so far, oldest first.
pub(super) fn searches_of(hub: &FakeHub) -> Vec<Asked> {
    let asked = hub.searches.lock().unwrap();
    asked
        .iter()
        .map(|o| {
            let untouched = o.cursor.is_none()
                && !o.sort_ascending
                && o.min_params_b.is_none()
                && o.max_params_b.is_none();
            (o.query.clone(), o.limit, o.sort_by, untouched)
        })
        .collect()
}

/// The kind of model each search `hub` was asked so far asked for, oldest
/// first.
pub(super) fn kinds(hub: &FakeHub) -> Vec<HfModelKind> {
    let asked = hub.searches.lock().unwrap();
    asked.iter().map(|o| o.kind).collect()
}

/// The files of `model_id` its search answer names: two quants for the
/// first recorded hit, and none for the second or the third; a vision
/// hit's quants beside its projector and importance matrix; one quant for
/// any other.
fn files(model_id: &str) -> Vec<String> {
    let names: &[&str] = match model_id {
        "owner/vision-GGUF" => &[
            "vision-Q4_K_M.gguf",
            "vision-Q6_k.gguf",
            "mmproj-vision-F16.gguf",
            "vision.imatrix.gguf",
        ],
        "MaziyarPanahi/Phi-4-mini-instruct-GGUF" => &["Q4_K_M.gguf", "Q8_0.gguf"],
        "unsloth/Phi-4-mini-instruct-GGUF" | "bartowski/microsoft_Phi-4-mini-instruct-GGUF" => {
            &["README.md"]
        }
        _ => &["Q6_K.gguf"],
    };
    names.iter().map(|name| (*name).to_owned()).collect()
}
