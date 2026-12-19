# snapshot_fixtures

<!-- module-docs:start -->

Fixtures `snapshot_tests.rs` reads with `include_str!`: three repositories'
model info as `https://huggingface.co/api/models/<repo>?blobs=true` answered
anonymously on 2026-12-19, each named `<owner>_<repo>.json` and kept to its
`id`, `sha`, `tags`, `gguf` (where it has one), `gated` (where it is) and a
few of its `siblings`. `ggml-org/tinygemma3-GGUF` holds a model, its
projector, a README and two files in its `test/` folder;
`google/gemma-3-1b-it-qat-q4_0-gguf` is a gated repository, whose digests
are there all the same; `audio-cpp/audio.cpp-gguf` holds a GGUF kept outside
LFS, with no SHA-256, beside one in LFS.

<!-- module-docs:end -->
