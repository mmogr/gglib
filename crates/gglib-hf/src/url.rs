//! URL construction helpers for `HuggingFace` API.
//!
//! This module provides pure functions for building `HuggingFace` API URLs,
//! ensuring consistent URL construction across all API calls.

use crate::kind::hub_filter;
use crate::models::{HfConfig, HfRepoRef};
use gglib_core::ports::huggingface::{HfSearchOptions, HfSortField, hub_file_url};
use url::Url;

/// Fields to explicitly expand in API requests.
///
/// `pipeline_tag` is what a chat search keeps its hits by; the Hub leaves it
/// out of a hit unless asked for it.
const EXPAND_FIELDS: &[&str] = &[
    "siblings",
    "gguf",
    "likes",
    "downloads",
    "tags",
    "pipeline_tag",
];

/// Build the expand parameters string for API URLs.
fn build_expand_params() -> String {
    EXPAND_FIELDS
        .iter()
        .map(|field| format!("expand[]={field}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// The Hub's own name for a sort order, as its `sort` parameter takes it.
const fn sort_param(field: HfSortField) -> &'static str {
    match field {
        HfSortField::Downloads => "downloads",
        HfSortField::Likes => "likes",
        HfSortField::Modified => "lastModified",
        HfSortField::Created => "createdAt",
        HfSortField::Alphabetical => "id",
    }
}

/// Build a search URL with all required parameters.
pub(crate) fn build_search_url(config: &HfConfig, query: &HfSearchOptions) -> Url {
    let direction = if query.sort_ascending { "1" } else { "-1" };

    let mut url = config.base_url.clone();

    let query_string = format!(
        "{}&{}&sort={}&direction={}&limit={}",
        hub_filter(query.kind),
        build_expand_params(),
        sort_param(query.sort_by),
        direction,
        query.limit.clamp(1, 100),
    );

    url.set_query(Some(&query_string));

    // The Hub pages by cursor; it ignores a page number.
    if let Some(cursor) = &query.cursor {
        let current = url.query().unwrap_or("");
        url.set_query(Some(&format!(
            "{current}&cursor={}",
            urlencoding::encode(cursor)
        )));
    }

    // The words go as typed: the `gguf` tag already keeps the search to GGUF
    // repositories, and an added "GGUF" word would hide the ones whose names
    // don't say so.
    if let Some(words) = query
        .query
        .as_deref()
        .map(str::trim)
        .filter(|w| !w.is_empty())
    {
        let current = url.query().unwrap_or("");
        url.set_query(Some(&format!(
            "{current}&search={}",
            urlencoding::encode(words)
        )));
    }

    url
}

/// Build a URL for the model tree endpoint.
pub(crate) fn build_tree_url(config: &HfConfig, repo: &HfRepoRef, path: Option<&str>) -> Url {
    let mut url = config.base_url.clone();

    let tree_path = path.map_or_else(
        || format!("{}/tree/main", repo.id()),
        |p| format!("{}/tree/main/{p}", repo.id()),
    );

    let base_path = url.path().trim_end_matches('/');
    url.set_path(&format!("{base_path}/{tree_path}"));

    url
}

/// The URL a repository's snapshot is asked at: the model info endpoint
/// with `blobs=true`, which gives each file's size and LFS SHA-256.
pub(crate) fn build_snapshot_url(config: &HfConfig, repo: &HfRepoRef) -> Url {
    let mut url = build_model_info_url(config, repo);
    url.set_query(Some("blobs=true"));
    url
}

/// The `owner/name` of the repository an address of the model API names
/// (`.../api/models/{owner}/{name}/...`), without its query; `None` for an
/// address outside it.
pub(crate) fn repo_named_by(url: &str) -> Option<String> {
    let path = Url::parse(url).map_or_else(
        |_| url.split(['?', '#']).next().unwrap_or(url).to_owned(),
        |url| url.path().to_owned(),
    );
    let (_, rest) = path.split_once("api/models/")?;
    let mut parts = rest.split('/').filter(|part| !part.is_empty());
    Some(format!("{}/{}", parts.next()?, parts.next()?))
}

/// Build a URL for the model info endpoint.
pub(crate) fn build_model_info_url(config: &HfConfig, repo: &HfRepoRef) -> Url {
    let mut url = config.base_url.clone();

    let base_path = url.path().trim_end_matches('/');
    url.set_path(&format!("{base_path}/{}", repo.id()));

    url
}

/// Build the URL of the endpoint that looks files up by path, on `main`.
pub(crate) fn build_paths_info_url(config: &HfConfig, repo: &HfRepoRef) -> Url {
    let mut url = config.base_url.clone();

    let base_path = url.path().trim_end_matches('/');
    url.set_path(&format!("{base_path}/{}/paths-info/main", repo.id()));

    url
}

/// Build the URL that serves the bytes of `file_path` on `main`, on the Hub
/// the client is configured for.
///
/// The address [`hub_file_url`] gives, which `HfClientPort::file_url`
/// answers a download by default, with the Hub's root taken from the
/// configured API base (its path less the `/api/models` the API lives
/// under), so the default configuration gives exactly that address.
pub(crate) fn build_resolve_url(config: &HfConfig, repo: &HfRepoRef, file_path: &str) -> Url {
    let mut url = config.base_url.clone();

    let base_path = url.path().trim_end_matches('/');
    let root = base_path.strip_suffix("/api/models").unwrap_or(base_path);
    url.set_path(&format!("{root}/{}/resolve/main/{file_path}", repo.id()));
    url.set_query(None);

    url
}

/// Build the URL that serves a file's bytes, from a bare `owner/name` repo ID:
/// [`hub_file_url`], with `None` for `main`.
///
/// This is the resolve endpoint: `HuggingFace` answers it with a redirect to the
/// CDN for LFS objects, and the CDN honours `Range` requests. `revision` may be
/// a branch, tag, or commit SHA.
///
/// Takes the repo ID as a string rather than an [`HfRepoRef`] so a caller
/// outside this crate, the pattern fallback in `gglib-download`'s
/// `cli_exec::api`, can reach it without the repo types becoming public API.
pub fn build_file_url(repo_id: &str, file_path: &str, revision: Option<&str>) -> String {
    hub_file_url(repo_id, file_path, revision.unwrap_or("main"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gglib_core::ports::huggingface::HfModelKind;

    fn default_config() -> HfConfig {
        HfConfig::default()
    }

    #[test]
    fn test_build_expand_params() {
        let params = build_expand_params();
        assert!(params.contains("expand[]=siblings"));
        assert!(params.contains("expand[]=gguf"));
        assert!(params.contains("expand[]=likes"));
        assert!(params.contains("expand[]=downloads"));
        assert!(params.contains("expand[]=tags"));
        assert!(params.contains("expand[]=pipeline_tag"));
        assert_eq!(params.matches("expand[]=").count(), 6);
    }

    #[test]
    fn test_build_search_url_default() {
        let config = default_config();
        let query = HfSearchOptions::new();

        let url = build_search_url(&config, &query);
        let url_str = url.as_str();

        assert!(url_str.starts_with("https://huggingface.co/api/models"));
        assert!(url_str.contains("filter=gguf"));
        assert!(url_str.contains("sort=downloads"));
        assert!(url_str.contains("direction=-1"));
        assert!(url_str.contains("limit=30"));
        assert!(url_str.contains("expand[]=likes"));
    }

    /// An image search asks for the `gguf` and `text-to-image` tags, and
    /// neither a library nor a pipeline.
    #[test]
    fn an_image_search_asks_for_the_gguf_and_text_to_image_tags() {
        let query = HfSearchOptions::new().with_kind(HfModelKind::Image);

        let url = build_search_url(&default_config(), &query);

        assert_eq!(filters(&url), ["gguf", "text-to-image"]);
        assert_names_no_library_or_pipeline(&url);
    }

    /// A chat search, the default, asks for the `gguf` tag alone: no library,
    /// which the Hub ignores, and no pipeline, which hid chat repositories.
    #[test]
    fn a_chat_search_asks_for_the_gguf_tag_alone() {
        let url = build_search_url(&default_config(), &HfSearchOptions::new());

        assert_eq!(filters(&url), ["gguf"]);
        assert_names_no_library_or_pipeline(&url);
    }

    /// The tags `url` asks for, in order.
    fn filters(url: &Url) -> Vec<String> {
        url.query_pairs()
            .filter(|(key, _)| key == "filter")
            .map(|(_, value)| value.into_owned())
            .collect()
    }

    fn assert_names_no_library_or_pipeline(url: &Url) {
        assert!(
            url.query_pairs()
                .all(|(key, _)| key != "library" && key != "pipeline_tag"),
            "{url}"
        );
    }

    /// The value `url` gives `name`, if it names it.
    fn param(url: &Url, name: &str) -> Option<String> {
        url.query_pairs()
            .find_map(|(key, value)| (key == name).then(|| value.into_owned()))
    }

    /// A first page names no cursor and no page number.
    #[test]
    fn a_first_page_names_no_cursor() {
        let url = build_search_url(&default_config(), &HfSearchOptions::new());

        assert_eq!(param(&url, "cursor"), None, "{url}");
        assert_eq!(param(&url, "p"), None, "{url}");
    }

    /// A later page sends the cursor it was given as one parameter, whatever
    /// it holds, and no page number.
    #[test]
    fn a_later_page_sends_its_cursor_whole() {
        for cursor in ["eyIkb3IiOlt7ImRv==", "a&search=x#y z"] {
            let query = HfSearchOptions::new()
                .with_query("qwen")
                .with_cursor(cursor);

            let url = build_search_url(&default_config(), &query);

            assert_eq!(param(&url, "cursor").as_deref(), Some(cursor), "{url}");
            assert_eq!(param(&url, "search").as_deref(), Some("qwen"), "{url}");
            assert_eq!(param(&url, "p"), None, "{url}");
        }
    }

    /// The words `url` searches for, if it names any.
    fn search(url: &Url) -> Option<String> {
        param(url, "search")
    }

    /// A search sends the words as typed, less the spaces around them, and
    /// adds none of its own.
    #[test]
    fn a_search_sends_the_words_as_typed() {
        for kind in [HfModelKind::Chat, HfModelKind::Image] {
            let query = HfSearchOptions::new()
                .with_query("  qwen unsloth 3.8 ")
                .with_kind(kind);

            let url = build_search_url(&default_config(), &query);

            assert_eq!(search(&url).as_deref(), Some("qwen unsloth 3.8"), "{url}");
        }
    }

    /// A search with no words, or only spaces, names no `search` at all.
    #[test]
    fn a_search_without_words_names_none() {
        for query in [
            HfSearchOptions::new(),
            HfSearchOptions::new().with_query("   "),
        ] {
            let url = build_search_url(&default_config(), &query);

            assert_eq!(search(&url), None, "{url}");
        }
    }

    #[test]
    fn test_build_search_url_with_sort() {
        let config = default_config();
        let query = HfSearchOptions::new().with_sort(HfSortField::Likes, true);

        let url = build_search_url(&config, &query);
        let url_str = url.as_str();

        assert!(url_str.contains("sort=likes"));
        assert!(url_str.contains("direction=1")); // ascending
    }

    /// Each order reaches the Hub under its own name: none is sent as
    /// another's, and so none is sorted by downloads but downloads.
    #[test]
    fn every_sort_field_is_sent_as_its_own_hub_parameter() {
        let sent = [
            (HfSortField::Downloads, "downloads"),
            (HfSortField::Likes, "likes"),
            (HfSortField::Modified, "lastModified"),
            (HfSortField::Created, "createdAt"),
            (HfSortField::Alphabetical, "id"),
        ];

        for (field, param) in sent {
            let query = HfSearchOptions::new().with_sort(field, false);
            let url = build_search_url(&default_config(), &query);
            let sort = url
                .query_pairs()
                .find_map(|(key, value)| (key == "sort").then(|| value.into_owned()));
            assert_eq!(sort.as_deref(), Some(param), "{field:?}");
        }
    }

    #[test]
    fn test_build_search_url_clamps_limit() {
        let config = default_config();

        // Test upper bound
        let query = HfSearchOptions {
            limit: 999,
            ..Default::default()
        };
        let url = build_search_url(&config, &query);
        assert!(url.as_str().contains("limit=100"));

        // Test lower bound
        let query = HfSearchOptions {
            limit: 0,
            ..Default::default()
        };
        let url = build_search_url(&config, &query);
        assert!(url.as_str().contains("limit=1"));
    }

    #[test]
    fn test_build_tree_url_root() {
        let config = default_config();
        let repo = HfRepoRef::new("TheBloke", "Llama-2-7B-GGUF");

        let url = build_tree_url(&config, &repo, None);

        assert_eq!(
            url.as_str(),
            "https://huggingface.co/api/models/TheBloke/Llama-2-7B-GGUF/tree/main"
        );
    }

    #[test]
    fn test_build_tree_url_subdir() {
        let config = default_config();
        let repo = HfRepoRef::new("TheBloke", "Llama-2-7B-GGUF");

        let url = build_tree_url(&config, &repo, Some("Q4_K_M"));

        assert_eq!(
            url.as_str(),
            "https://huggingface.co/api/models/TheBloke/Llama-2-7B-GGUF/tree/main/Q4_K_M"
        );
    }

    /// A snapshot is the model info asked with `blobs=true`.
    #[test]
    fn a_snapshot_is_the_model_info_with_blobs() {
        let repo = HfRepoRef::new("ggml-org", "tinygemma3-GGUF");

        let url = build_snapshot_url(&default_config(), &repo);

        assert_eq!(
            url.as_str(),
            "https://huggingface.co/api/models/ggml-org/tinygemma3-GGUF?blobs=true"
        );
    }

    /// The repository an address names is its owner and name alone: no
    /// query, no path past them, and none for an address outside the model
    /// API.
    #[test]
    fn the_repository_an_address_names_has_no_query() {
        for (url, named) in [
            (
                "https://huggingface.co/api/models/owner/name?blobs=true",
                Some("owner/name"),
            ),
            (
                "https://huggingface.co/api/models/TheBloke/Llama-2-7B-GGUF/tree/main",
                Some("TheBloke/Llama-2-7B-GGUF"),
            ),
            (
                "http://127.0.0.1:9/api/models/o/r?blobs=true#x",
                Some("o/r"),
            ),
            ("/api/models/Org/Model", Some("Org/Model")),
            ("api/models/Org/Model?blobs=true", Some("Org/Model")),
            ("https://huggingface.co/api/models/", None),
            (
                "https://huggingface.co/api/models/only-owner?blobs=true",
                None,
            ),
            ("https://huggingface.co/o/r/resolve/main/m.gguf", None),
        ] {
            assert_eq!(repo_named_by(url).as_deref(), named, "{url}");
        }
    }

    #[test]
    fn test_build_model_info_url() {
        let config = default_config();
        let repo = HfRepoRef::new("TheBloke", "Llama-2-7B-GGUF");

        let url = build_model_info_url(&config, &repo);

        assert_eq!(
            url.as_str(),
            "https://huggingface.co/api/models/TheBloke/Llama-2-7B-GGUF"
        );
    }

    /// A file is looked up by path at the repository's `paths-info` on main.
    #[test]
    fn the_paths_info_url_is_the_repositorys_on_main() {
        let repo = HfRepoRef::new("Comfy-Org", "Qwen-Image-2.1");

        let url = build_paths_info_url(&default_config(), &repo);

        assert_eq!(
            url.as_str(),
            "https://huggingface.co/api/models/Comfy-Org/Qwen-Image-2.1/paths-info/main"
        );
    }

    /// A head is read from the very address the native downloader fetches
    /// the whole file from, a file in a folder included.
    #[test]
    fn a_head_is_read_where_the_downloader_reads_the_file() {
        let repo = HfRepoRef::new("Comfy-Org", "Qwen-Image-2.1");
        let path = "vae/qwen_image_2.1_vae_bf16.safetensors";

        let url = build_resolve_url(&default_config(), &repo, path);

        assert_eq!(
            url.as_str(),
            build_file_url("Comfy-Org/Qwen-Image-2.1", path, None)
        );
    }

    /// A Hub at another address is asked at its own root.
    #[test]
    fn a_configured_hub_serves_files_from_its_own_root() {
        let config = HfConfig {
            base_url: Url::parse("http://127.0.0.1:9/api/models").unwrap(),
            ..HfConfig::default()
        };
        let repo = HfRepoRef::new("leejet", "FLUX.1-schnell-gguf");

        let url = build_resolve_url(&config, &repo, "flux1-schnell-q8_0.gguf");

        assert_eq!(
            url.as_str(),
            "http://127.0.0.1:9/leejet/FLUX.1-schnell-gguf/resolve/main/flux1-schnell-q8_0.gguf"
        );
    }

    /// The resolve-endpoint shape the native downloader depends on: `None`
    /// revision means `main`, and an explicit one is substituted verbatim.
    #[test]
    fn test_build_file_url() {
        assert_eq!(
            build_file_url("TheBloke/Llama-2-7B-GGUF", "llama-2-7b.Q4_K_M.gguf", None),
            "https://huggingface.co/TheBloke/Llama-2-7B-GGUF/resolve/main/llama-2-7b.Q4_K_M.gguf"
        );

        assert_eq!(
            build_file_url("TheBloke/Llama-2-7B-GGUF", "model.gguf", Some("abc123")),
            "https://huggingface.co/TheBloke/Llama-2-7B-GGUF/resolve/abc123/model.gguf"
        );
    }
}
