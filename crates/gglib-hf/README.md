# gglib-hf

<!-- crate-header:start -->
![Tests](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-hf-tests.json) ![Coverage](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-hf-coverage.json) ![LOC](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-hf-loc.json) ![Complexity](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/mmogr/gglib/badges/gglib-hf-complexity.json)

Layer: **infrastructure** · [workspace diagram](../README.md#architecture-overview)
<!-- crate-header:end -->

`HuggingFace` Hub client for gglib — searching, browsing, and resolving GGUF models on the Hub. Implements `HfClientPort` from `gglib-core`.

Resolving a repository to the right quantization is the step that turns "I want
this model" into a concrete file to fetch.

## Architecture

This crate is in the **Infrastructure Layer** — it implements the `HfClientPort` trait from `gglib-core`.

## Internal Structure

```text
gglib-core (port definition)        gglib-hf (adapter implementation)
┌─────────────────────────────┐     ┌────────────────────────────────┐
│  HfClientPort trait         │◄────│  impl HfClientPort for HfClient│
│  HfSearchOptions            │     │  DefaultHfClient type alias    │
│  HfSortField                │     │  HfClientConfig                │
│  HfSearchResult             │     │  Internal: HttpBackend,        │
│  HfRepoInfo                 │     │            parsing, url, models│
│  HfQuantInfo, HfFileInfo    │     └────────────────────────────────┘
│  HfPortError                │
└─────────────────────────────┘
```

**Module Descriptions:**
- **`config.rs`** — Client configuration (tokens, base URLs)
- **`error.rs`** — Error types for API failures
- **`http.rs`** — HTTP backend abstraction for testability: JSON reads and a ranged read of a file's head
- **`kind.rs`** — What each `HfModelKind` of search is: the tags it asks the Hub for, and which hits it keeps
- **`models.rs`** — The client's own configuration, and a repository's reference
- **`parsing.rs`** — JSON parsing: a model's summary (`repo_info_from_json`, the one reader of a search hit and of a model info), and a repository's snapshot (`snapshot_from_json`): the model info asked with `blobs=true`, read as its commit, its summary and every file with its size and SHA-256
- **`port.rs`** — `HfClientPort` trait implementation
- **`url.rs`** — URL construction helpers, the Hub's own name for each `HfSortField`, a file's address at the configured Hub's root, and the one reading of a repository out of an API address (`repo_named_by`)
- **`client/`** — HTTP client implementation and `HuggingFace` API integration

## Usage

```rust,no_run
use gglib_core::ports::huggingface::{HfClientPort, HfSearchOptions};
use gglib_hf::{DefaultHfClient, HfClientConfig};

async fn example() {
    // Create a client with optional authentication
    let config = HfClientConfig::new().with_optional_token(Some("hf_...".to_owned()));
    let client = DefaultHfClient::new(&config);

    // Search for models
    let options = HfSearchOptions {
        query: Some("llama".to_string()),
        limit: 10,
        ..Default::default()
    };
    let response = client.search(&options).await.unwrap();

    // What a repository holds, in one request: its commit and every file
    // with its size and SHA-256, and its variants grouped from them
    let snapshot = client.snapshot("TheBloke/Llama-2-7B-GGUF").await.unwrap();
    let variants = snapshot.variants();
}
```

## Features

- **Model Search**: Search `HuggingFace` Hub for GGUF models with pagination and sorting, of
  models that chat (`filter=gguf`, keeping the hits whose pipeline is a chat one or none) or
  text-to-image ones (`filter=gguf&filter=text-to-image`). The Hub's parameter count, which
  it reads from one file that can be a draft's, stands unless the hit's file names state a
  count more than twice it; only such a hit's files are sized, from its repository's snapshot
  (one request each, eight hits at once), and its count is the one its largest weights could
  hold, before the size filters judge it
- **Snapshot**: What a repository holds, in one request
  (`GET /api/models/{owner}/{name}?blobs=true`): its commit, its summary, and every file in
  every folder with its size and SHA-256. A file's SHA-256 is its `lfs.sha256` when that is 64
  hex characters; a file outside LFS has none. An answer that names no commit is an invalid
  response. A repository the Hub does not have, or will not show without a token, is named by
  owner and name alone, never with the request's query
- **Variants**: A snapshot's GGUF files, in any folder, grouped into shard sets, each
  labelled as its uploader named it (`UD-Q4_K_XL`, `Q3_K_P`, `FastMTP-32K`), a quant spelt in
  capitals (`Q6_k` is `Q6_K`), with no quant read from a name, so no two distinct files are
  merged as shards. A projector is a variant of its own, never a shard of another
- **A File's Head**: A file's first bytes, read with a `Range` from the address a download
  fetches it from: the resolve endpoint at the configured Hub's root
- **Authenticated Access**: Optional `HuggingFace` token for gated models

## Design Decisions

1. **Port Pattern**: Core owns the trait and DTOs, this crate implements the adapter
2. **Generic HTTP Backend**: `HfClient<B: HttpBackend>` allows testing with mock backends
3. **No Re-exports**: Types flow through `gglib-core` ports, not transitional aliases
4. **Split Modules**: One module per concern, as listed above
