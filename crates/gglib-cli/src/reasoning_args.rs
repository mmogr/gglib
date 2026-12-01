//! Value parsers for the two reasoning controls, and the note a level the
//! model's template does not list earns, shared by every CLI surface that
//! offers them.
//!
//! Three surfaces spell the same pair of flags — `SamplingArgs` (per run),
//! `gglib model update` (per model) and `gglib config profile set` (per
//! profile) — and a parser that only one of them used would be a rejection
//! message the other two did not give. So the parsing, and more importantly
//! the *refusals*, live here once.
//!
//! Both refusals are quotations rather than inventions. The effort vocabulary
//! is [`ReasoningEffort`]'s, and the budget range is llama-server's own
//! (`-1..=i32::MAX`, measured in [ADR 0007] finding 7c): a value below `-1`
//! comes back from upstream as a clean HTTP 400 naming that range, so the CLI
//! says the same thing rather than a paraphrase of it.
//!
//! [ADR 0007]: https://github.com/mmogr/gglib/blob/main/docs/adr/0007-ask-the-server-for-template-capabilities.md

use gglib_core::domain::ReasoningEffort;

/// What `--reasoning-budget-tokens` refuses, in upstream's words.
///
/// Kept identical to `read_reasoning_budget_tokens`' `expected` string in
/// `gglib_core::domain::inference`, so a value refused at the flag and the
/// same value refused over HTTP are refused with one sentence.
pub(crate) const BUDGET_RANGE: &str =
    "an integer >= -1 (-1 defers to the launch default, 0 stops thinking)";

/// Parse a `--reasoning-effort` level.
///
/// # Errors
///
/// Returns the accepted vocabulary for anything outside it — and, for
/// `"none"`, points at the flag that turns thinking off. `"none"` is the one
/// wrong answer a user is likely to *reason their way to*: it is no level,
/// and gglib's thinking off is the budget.
pub(crate) fn parse_effort(s: &str) -> Result<ReasoningEffort, String> {
    if let Some(level) = ReasoningEffort::from_wire(s) {
        return Ok(level);
    }
    if s.eq_ignore_ascii_case("none") {
        return Err(format!(
            "'none' is not a level. To stop thinking, pass \
             `--reasoning-budget-tokens 0`. Levels: {}",
            ReasoningEffort::wire_vocabulary()
        ));
    }
    Err(format!(
        "expected one of: {}",
        ReasoningEffort::wire_vocabulary()
    ))
}

/// The note `--reasoning-effort <level>` prints for a model whose template
/// rejects `level`, or whose template's list is known and does not hold it;
/// `None` when the list holds it, or both lists are unknown. `listed` and
/// `rejected` are the model's lists
/// (`gglib_core::domain::reasoning_effort_levels` and
/// `gglib_core::domain::reasoning_effort_rejected`, `None` when unknown), and
/// `done` says what happens to the level anyway: `"is stored"`, `"would be
/// stored"` or `"is sent"`.
///
/// A note and never a refusal: a template's capabilities are read, never used
/// to edit a request. A rejected level is answered by llama-server with an
/// error (`minimal` and `max` on Qwen3.8); a level the list only leaves out
/// can still work (`high` on Qwen3.8).
pub(crate) fn unlisted_effort_note(
    level: ReasoningEffort,
    listed: Option<&[ReasoningEffort]>,
    rejected: Option<&[ReasoningEffort]>,
    done: &str,
) -> Option<String> {
    if rejected.is_some_and(|rejected| rejected.contains(&level)) {
        return Some(format!(
            "Note: this model's template rejects the reasoning-effort level {level}. \
             llama-server answers a request that carries it with an error (HTTP 400). \
             The level {done} all the same."
        ));
    }
    let listed = listed?;
    if listed.contains(&level) {
        return None;
    }
    let lists = if listed.is_empty() {
        "lists no reasoning-effort level".to_owned()
    } else {
        let names: Vec<&str> = listed.iter().map(|l| l.as_str()).collect();
        format!("lists the reasoning-effort levels {}", names.join(", "))
    };
    Some(format!(
        "Note: this model's template {lists}, and not {level}. \
         The level {done} all the same: one the list leaves out can still work."
    ))
}

/// Parse a `--reasoning-budget-tokens` value.
///
/// # Errors
///
/// Rejects exactly what upstream rejects — anything below `-1` — and nothing
/// else. `i32::MAX` is upstream's ceiling and clap's `i32` parse enforces it.
pub(crate) fn parse_budget(s: &str) -> Result<i32, String> {
    let n: i32 = s.parse().map_err(|_| format!("expected {BUDGET_RANGE}"))?;
    if n < -1 {
        return Err(format!("expected {BUDGET_RANGE}"));
    }
    Ok(n)
}

#[cfg(test)]
#[path = "reasoning_args_tests.rs"]
mod reasoning_args_tests;
