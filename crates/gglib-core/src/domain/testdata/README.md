# testdata

<!-- module-docs:start -->

Fixtures the domain's tests read with `include_str!`.

- `image_families/` — the tensor tables of thirteen image-model files (eight
  measured, five cut from their headers alone), one sorted
  `name<TAB>shape` list per file, which `image_family_goldens.rs` reads for
  the tests that sniff a family or check a component's role.
- `thinking/` — a Qwen3.8 27B thinking trace from a bug-finding run, and the
  lines the research rule that settled `ThinkingLine`'s rule gives for it,
  which `agent/thinking_line_tests.rs` reads.

<!-- module-docs:end -->
