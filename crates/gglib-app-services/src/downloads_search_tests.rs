//! The Hub search and the lookup by ID: what the Hub is asked, and the
//! summary the browser is answered with.

use std::sync::Arc;

use gglib_core::ports::huggingface::fake_hub::FakeHub;
use gglib_core::ports::{HfModelKind, HfRepoInfo, HfSortField};

use super::*;
use crate::error::GuiError;
use crate::test_support::{MockDownloadManager, listed_hub};

/// A Hub that answers every search with one page of `hits`, each held as
/// a repository of one `Q4_K_M` variant and a projector.
fn searched(hits: Vec<HfRepoInfo>) -> FakeHub {
    let ids: Vec<&str> = hits.iter().map(|hit| hit.model_id.as_str()).collect();
    let hub = listed_hub(&ids).searching(hits.clone());
    hits.into_iter().fold(hub, FakeHub::with_info)
}

/// What each search `hub` was asked so far asked for, oldest first.
fn asked(hub: &FakeHub) -> Vec<HfSearchOptions> {
    hub.searches.lock().unwrap().clone()
}

/// The second hit of the search recorded in `gglib-hf`'s `search_fixture.json`,
/// as `gglib-hf` reads it, with a chat template the browser does not show.
fn recorded_hit() -> HfRepoInfo {
    HfRepoInfo {
        model_id: "unsloth/Phi-4-mini-instruct-GGUF".to_string(),
        name: "Phi-4-mini-instruct-GGUF".to_string(),
        author: Some("unsloth".to_string()),
        downloads: 117_114,
        likes: 153,
        parameters_b: Some(3.836_021_856),
        description: None,
        last_modified: None,
        chat_template: Some("{% for message in messages %}".to_string()),
        architecture: Some("phi3".to_string()),
        context_length: Some(131_072),
        tags: vec!["gguf".to_string(), "phi3".to_string()],
        file_paths: Vec::new(),
    }
}

fn ops_over(hub: Arc<FakeHub>) -> DownloadOps {
    DownloadOps::new(DownloadDeps {
        downloads: Arc::new(MockDownloadManager::new()),
        hf: hub,
        gguf_parser: Arc::new(gglib_core::ports::NoopGgufParser),
        models_directory: None,
        core: None,
    })
}

/// The Hub is asked for what the request names, in every order: the order
/// is the request's own, and none is asked for as another.
#[tokio::test]
async fn a_search_asks_the_hub_for_exactly_what_the_request_names() {
    for sort_by in [
        HfSortField::Downloads,
        HfSortField::Likes,
        HfSortField::Modified,
        HfSortField::Created,
        HfSortField::Alphabetical,
    ] {
        let hub = FakeHub::default();
        let request = HfSearchRequest {
            query: Some("phi-4 mini".to_string()),
            min_params_b: Some(1.5),
            max_params_b: Some(8.0),
            cursor: Some("c2".to_string()),
            limit: 7,
            sort_by,
            sort_ascending: true,
            kind: HfModelKind::Image,
        };

        let found = search_hf_models(&hub, request).await.expect("a page");

        assert_eq!(
            (found.next_cursor.as_deref(), found.total_count),
            (Some("after-c2"), None)
        );
        let asked = asked(&hub);
        let [options] = asked.as_slice() else {
            panic!("one search was made: {asked:?}");
        };
        assert_eq!(options.query.as_deref(), Some("phi-4 mini"));
        assert_eq!(
            (options.min_params_b, options.max_params_b),
            (Some(1.5), Some(8.0))
        );
        assert_eq!((options.cursor.as_deref(), options.limit), (Some("c2"), 7));
        assert_eq!(options.sort_by, sort_by);
        assert!(options.sort_ascending);
        assert_eq!(options.kind, HfModelKind::Image);
    }
}

/// A request that names no kind, as every client sent before image search,
/// and no cursor is read as a chat search of the first page.
#[tokio::test]
async fn a_request_that_names_no_kind_asks_for_chat_models() {
    let request: HfSearchRequest = serde_json::from_str(
        r#"{"query": null, "min_params_b": null, "max_params_b": null, "limit": 5}"#,
    )
    .expect("a request without a kind");
    assert_eq!(request.kind, HfModelKind::Chat);
    let hub = FakeHub::default();

    search_hf_models(&hub, request).await.expect("a page");

    let asked = asked(&hub);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].kind, HfModelKind::Chat);
    assert_eq!(asked[0].cursor, None);
}

/// The summary the browser is sent: the hit's fields under the wire's names,
/// whether it calls tools in place of its chat template.
const RECORDED_HIT_ON_THE_WIRE: &str = r#"{
    "id": "unsloth/Phi-4-mini-instruct-GGUF",
    "name": "Phi-4-mini-instruct-GGUF",
    "author": "unsloth",
    "downloads": 117114,
    "likes": 153,
    "last_modified": null,
    "parameters_b": 3.836021856,
    "description": null,
    "tags": ["gguf", "phi3"],
    "supports_tool_calls": false
}"#;

/// The browser's search is the one function the CLI calls, over the
/// handler's own Hub client, and each hit is answered as the summary the
/// browser shows.
#[tokio::test]
async fn the_browsers_search_is_the_shared_search_over_its_own_hub() {
    let hub = Arc::new(searched(vec![recorded_hit()]));
    let ops = ops_over(Arc::clone(&hub));
    let request = || HfSearchRequest {
        query: Some("phi-4 mini".to_string()),
        limit: 7,
        sort_by: HfSortField::Likes,
        ..HfSearchRequest::default()
    };

    let from_the_browser = ops.search_hf_models(request()).await.expect("a page");
    let from_the_cli = search_hf_models(hub.as_ref(), request())
        .await
        .expect("a page");

    let wire = |found| serde_json::to_value(found).unwrap();
    let expected: serde_json::Value = serde_json::from_str(RECORDED_HIT_ON_THE_WIRE).unwrap();
    assert_eq!(
        wire(&from_the_browser),
        serde_json::json!({
            "models": [expected],
            "next_cursor": "after-first",
            "total_count": null,
        })
    );
    assert_eq!(wire(&from_the_browser), wire(&from_the_cli));
    // Both asked the Hub for the request, and so for the same thing.
    let asked: Vec<_> = asked(&hub)
        .into_iter()
        .map(|o| (o.query, o.limit, o.sort_by))
        .collect();
    let named = (Some("phi-4 mini".to_string()), 7, HfSortField::Likes);
    assert_eq!(asked, [named.clone(), named]);
}

/// A repository looked up by its ID is answered as the summary a search
/// answers it as.
#[tokio::test]
async fn a_repository_looked_up_by_its_id_is_the_summary_a_search_gives() {
    let hub = Arc::new(searched(vec![recorded_hit()]));
    let ops = ops_over(hub);

    let looked_up = ops
        .get_model_summary("unsloth/Phi-4-mini-instruct-GGUF")
        .await
        .expect("a summary");

    let expected: serde_json::Value = serde_json::from_str(RECORDED_HIT_ON_THE_WIRE).unwrap();
    assert_eq!(serde_json::to_value(&looked_up).unwrap(), expected);
}

/// A repository the Hub does not hold is not found: only its rate limit
/// is answered otherwise.
#[tokio::test]
async fn a_repository_the_hub_does_not_hold_is_not_found() {
    let ops = ops_over(Arc::new(FakeHub::default()));

    let missing = ops.get_model_summary("nobody/nothing").await;

    assert!(
        matches!(&missing, Err(GuiError::NotFound { entity: "model", id })
            if id.starts_with("nobody/nothing: ")),
        "{missing:?}"
    );
}

/// A search the Hub's rate limit refuses is the limit, with the Hub's
/// reason.
#[tokio::test]
async fn a_search_the_hub_refuses_says_why() {
    let hub = FakeHub::default().api_limited();

    let refused = search_hf_models(&hub, HfSearchRequest::default()).await;

    assert!(
        matches!(&refused, Err(GuiError::HubLimited { message, .. })
            if message == "HF search failed: Hugging Face's rate limit lifts in 2:14"),
        "{refused:?}"
    );
}

/// Each hit says whether it calls tools by the chat template its search
/// answer carries (one that names `tools` says yes under a repo id that says
/// nothing; the recorded plain one says no), and no model info is asked for.
#[tokio::test]
async fn a_search_says_which_hits_call_tools_without_asking_for_their_model_info() {
    let mut tooled = recorded_hit();
    tooled.model_id = "owner/tooled-GGUF".to_string();
    tooled.chat_template = Some("{% if tools %}{{ tools | tojson }}{% endif %}".to_string());
    let hub = Arc::new(searched(vec![recorded_hit(), tooled]));

    let ops = ops_over(Arc::clone(&hub));

    let found = ops.search_hf_models(HfSearchRequest::default()).await;

    let models = found.expect("a page").models;
    let calls: Vec<_> = models.iter().map(|m| m.supports_tool_calls).collect();
    assert_eq!(calls, [false, true]);
    assert!(hub.snapshots_asked.lock().unwrap().is_empty());
}
