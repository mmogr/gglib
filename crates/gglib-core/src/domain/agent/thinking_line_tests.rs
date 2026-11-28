//! The thinking line: a recorded trace's lines in pieces of any size, the
//! rule's parts one at a time, the hold with the clock as an argument, and a
//! new stretch of thinking starting fresh.

use std::time::{Duration, Instant};

use super::{Openers, ThinkingLine};

/// A Qwen3.8 27B trace of a bug-finding run (3,078 characters).
const TRACE: &str = include_str!("../testdata/thinking/qwen38_shopbug_trace.txt");

/// The lines the 2026-11-28 research rule gives for [`TRACE`], in order,
/// with no hold: written by that rule's script, not by this code.
const TRACE_LINES: &str = include_str!("../testdata/thinking/qwen38_shopbug_lines.json");

fn trace_lines() -> Vec<String> {
    serde_json::from_str(TRACE_LINES).expect("the expected lines are a JSON list")
}

/// `text` cut into pieces of `size` characters, never inside one.
fn pieces(text: &str, size: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    chars.chunks(size).map(|c| c.iter().collect()).collect()
}

/// Every line `text` gives with no hold, fed in pieces of `size` characters.
fn openers_of(text: &str, size: usize) -> Vec<String> {
    let mut openers = Openers::default();
    pieces(text, size)
        .iter()
        .flat_map(|piece| openers.push(piece))
        .collect()
}

/// Every line of `text`, fed whole.
fn lines_of(text: &str) -> Vec<String> {
    openers_of(text, usize::MAX)
}

/// Words as the rule counts them: runs of two or more ASCII letters or `_`.
fn words(line: &str) -> usize {
    line.split(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
        .filter(|word| word.len() >= 2)
        .count()
}

#[test]
fn the_recorded_trace_gives_its_lines_in_pieces_of_any_size() {
    let expected = trace_lines();
    assert_eq!(expected.len(), 14);
    for size in [1, 2, 3, 4, 5, 7, 13, 64, 500, usize::MAX] {
        assert_eq!(openers_of(TRACE, size), expected, "pieces of {size}");
    }
}

#[test]
fn no_line_has_fewer_than_three_words() {
    for line in trace_lines() {
        assert!(words(&line) >= 3, "{line}");
    }
    let short = "Wait.\n\nHmm. OK. Right.\n\nYes.\nNo.\nSo.\nThe fourth line is never read.\n\n\
                 3.8 vs 2787.\n\nOK, so.";
    assert_eq!(lines_of(short), Vec::<String>::new());
}

#[test]
fn an_opener_of_one_or_two_words_is_skipped_for_the_sentence_after_it() {
    assert_eq!(
        lines_of("Wait. Let me check the cache key.\n"),
        ["Let me check the cache key."]
    );
    assert_eq!(
        lines_of("Hmm.\nOh wait!\nThe key ignores the quantity.\n"),
        ["The key ignores the quantity."]
    );
}

#[test]
fn only_a_leading_mark_and_a_wrapping_bold_are_dropped() {
    assert_eq!(
        lines_of("## Root cause: the cache key\n"),
        ["Root cause: the cache key"]
    );
    assert_eq!(
        lines_of("- First, read the failing test.\n\n2) Then read rules.py closely.\n"),
        [
            "First, read the failing test.",
            "Then read rules.py closely."
        ]
    );
    assert_eq!(
        lines_of("**Smallest fix:** change `line_key` to take the quantity.\n"),
        ["Smallest fix: change `line_key` to take the quantity."]
    );
    assert_eq!(
        lines_of("* **Plan:** read cache.py first\n"),
        ["Plan: read cache.py first"]
    );
}

#[test]
fn a_sentence_ends_only_after_a_lowercase_letter_a_bracket_a_backtick_or_a_quote() {
    assert_eq!(
        lines_of("Next, take a look at rules.py and cache.py. Then the test.\n"),
        ["Next, take a look at rules.py and cache.py."]
    );
    assert_eq!(
        lines_of("Qwen 3.8 gives 2787. So the bulk price applies here.\n"),
        ["Qwen 3.8 gives 2787. So the bulk price applies here."]
    );
    assert_eq!(
        lines_of("It calls `line_total`. That is the bug.\n"),
        ["It calls `line_total`."]
    );
}

#[test]
fn a_long_sentence_is_cut_on_a_word_with_an_ellipsis() {
    let long = "So the root cause is that the cache key in shop/cache.py only uses \
                the SKU and never the quantity, which is why.\n";
    let lines = lines_of(long);
    assert_eq!(
        lines,
        ["So the root cause is that the cache key in shop/cache.py only uses the…"]
    );
    assert!(lines[0].chars().count() <= 73);
}

#[test]
fn text_inside_a_code_fence_gives_no_line() {
    let text = "```python\ndef line_key(sku, qty): return sku\n\nprint the key first.\n```\n\n\
                Now the key takes the quantity too.\n";
    assert_eq!(lines_of(text), ["Now the key takes the quantity too."]);
}

/// A line found sooner than four seconds after the last waits; a newer one
/// replaces it; the first piece once the four seconds have passed takes the
/// newest out.
#[test]
fn a_new_line_goes_out_at_most_once_every_four_seconds() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut line = ThinkingLine::default();

    assert_eq!(
        line.push("Let me read the failing test first.\n\n", at(0)),
        Some("Let me read the failing test first.".to_owned())
    );
    assert_eq!(
        line.push("Then I check the cache key.\n\n", at(1_000)),
        None
    );
    assert_eq!(
        line.push("Then I check the price rules.\n\n", at(2_000)),
        None
    );
    assert_eq!(line.push("And", at(3_999)), None);
    assert_eq!(
        line.push(" more", at(4_000)),
        Some("Then I check the price rules.".to_owned())
    );
    assert_eq!(line.push(" text", at(9_000)), None, "nothing waits");
    assert_eq!(
        line.push(" here.\n\nOne more look at the test.\n", at(9_001)),
        Some("One more look at the test.".to_owned())
    );
}

/// With four seconds between pieces nothing is held back, so the line a
/// person sees follows every paragraph of the trace.
#[test]
fn the_trace_a_character_every_four_seconds_shows_every_line() {
    let start = Instant::now();
    let mut line = ThinkingLine::default();
    let shown: Vec<String> = pieces(TRACE, 1)
        .iter()
        .zip(0_u64..)
        .filter_map(|(piece, n)| line.push(piece, start + Duration::from_secs(4 * n)))
        .collect();
    assert_eq!(shown, trace_lines());
}

/// A stretch that ended inside a fence, mid-paragraph and just after a line
/// leaves nothing behind: the next one's first line goes out at once, and
/// is its own.
#[test]
fn a_new_stretch_of_thinking_starts_fresh() {
    let now = Instant::now();
    let mut line = ThinkingLine::default();
    assert!(
        line.push("Let me look at the code.\n\n```\nkey =", now)
            .is_some()
    );

    line.restart();

    assert_eq!(
        line.push("The tool says the key ignores the quantity.\n", now),
        Some("The tool says the key ignores the quantity.".to_owned())
    );
}
