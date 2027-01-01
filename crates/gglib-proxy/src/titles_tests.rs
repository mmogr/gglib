//! Tests for [`super`]: recorded llama-server replies, read and judged.

use gglib_core::domain::title;

use super::text_of;

/// A title request's answer from llama-server b12110 serving Qwen3-4B
/// `Q4_K_M`, recorded 2026-11-16 with a thinking budget of 0 alone: the
/// start of the model's reasoning, cut off at the token cap.
const BUDGET_ONLY: &[u8] =
    include_bytes!("../tests/fixtures/llama_b12110_qwen3_title_budget0.json");

/// The same request with `enable_thinking: false` beside the budget, which is
/// how a title is asked for (`contracts/proxy/titles.json`).
const BUDGET_AND_SWITCH: &[u8] =
    include_bytes!("../tests/fixtures/llama_b12110_qwen3_title_budget0_enable_thinking_false.json");

#[test]
fn a_recorded_title_is_kept_and_recorded_reasoning_is_no_title() {
    assert_eq!(
        title::accept(&text_of(BUDGET_AND_SWITCH)).as_deref(),
        Some("Paris is the capital of France")
    );
    // Cut off in its only line, which is read as no text at all.
    assert_eq!(text_of(BUDGET_ONLY), "");
    assert_eq!(title::accept(&text_of(BUDGET_ONLY)), None);
}
