# variants_fixtures

<!-- module-docs:start -->

Fixtures `variants_tests.rs` reads with `include_str!`, each through the
snapshot a model-info answer naming its files would give: twelve
repositories' trees as
`https://huggingface.co/api/models/<repo>/tree/main?recursive=true` answered
on 2026-11-02 (the two named below as 2026-11-12 on that day,
`unsloth/Qwen4-35B-A3B-GGUF` on 2026-12-13, and `unsloth/Qwen3.8-27B-GGUF`'s
GGUF files on 2026-10-04), each named `<owner>_<repo>.json` and kept to each
entry's type, path and size.
Together they hold a quant line per file (bartowski, mradermacher), Unsloth
Dynamic labels beside plain ones, a folder of shards per variant
(`unsloth/DeepSeek-V3.1-GGUF`), drafts and MTP heads beside their models
(HauhauCS, Mia-AiLab), a repository of one file
(`google/gemma-3-1b-it-qat-q4_0-gguf`), and, from 2026-11-12, quants spelt
in mixed case beside three projectors (DavidAU's gemma-4-31B) and an
importance matrix beside its `i1` quants (mradermacher's gemma-3-12b), and,
from 2026-12-13, drafts and MTP heads named ahead of the model's name
(`dflash-Qwen4-35B-A3B-Q4_K_M`, `mtp-Qwen4-35B-A3B-BF16`) beside the model's
folders of shards (`unsloth/Qwen4-35B-A3B-GGUF`).

<!-- module-docs:end -->
