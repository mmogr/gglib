//! The reply text a frame carries, and what `gglib run show` writes of it.

use std::io::Write;

use gglib_core::domain::runs::THINKING_WRAPPED_UP;
use serde_json::Value;

/// The content delta of a chat-completion chunk, when it has one. Progress,
/// reasoning and error frames carry none.
pub(super) fn delta_text(frame: &str) -> Option<String> {
    let value: Value = serde_json::from_str(frame).ok()?;
    value
        .pointer("/choices/0/delta/content")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Whether a frame is the mark a run logs when a person wrapped up its
/// thinking, in either kind of run's log.
pub(super) fn is_wrapped_up(frame: &str) -> bool {
    serde_json::from_str::<Value>(frame)
        .is_ok_and(|value| value.get("type").and_then(Value::as_str) == Some("thinking_wrapped_up"))
}

/// Write what logged frame `frame` shows: its reply text to `out` as it
/// comes, and a run's mark as a line of its own to `err`, so `out` stays
/// the reply alone.
pub(super) fn show_frame(frame: &str, out: &mut impl Write, err: &mut impl Write) {
    if let Some(text) = delta_text(frame) {
        let _ = write!(out, "{text}");
        let _ = out.flush();
    } else if is_wrapped_up(frame) {
        let _ = writeln!(err, "\n  {THINKING_WRAPPED_UP}.");
    }
}

/// Whether `show` without `--follow` has printed everything the run had
/// logged when it was asked: `last_seq` is that count.
pub(super) const fn past_snapshot(follow: bool, last_seq: u32, seq: u32) -> bool {
    !follow && seq >= last_seq
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_content_delta_is_reply_text() {
        let chunk = r#"{"choices":[{"delta":{"content":"Hi"}}]}"#;
        assert_eq!(delta_text(chunk).as_deref(), Some("Hi"));
        for other in [
            r#"{"choices":[{"delta":{"reasoning_content":"hmm"}}]}"#,
            r#"{"choices":[{"delta":{"content":""}}]}"#,
            r#"{"prompt_progress":{"processed":10,"total":20}}"#,
            r#"{"error":{"message":"boom"}}"#,
            "not json",
        ] {
            assert_eq!(delta_text(other), None, "{other}");
        }
    }

    /// The mark is no reply text, and is told apart from every frame that is
    /// not it, in an agent run's log and among a chat run's chunks.
    #[test]
    fn the_mark_is_told_apart_and_is_no_reply_text() {
        let mark = r#"{"type":"thinking_wrapped_up"}"#;
        assert!(is_wrapped_up(mark));
        assert_eq!(delta_text(mark), None);
        for other in [
            r#"{"type":"reasoning_delta","content":"hmm"}"#,
            r#"{"choices":[{"delta":{"content":"Hi"}}]}"#,
            "not json",
        ] {
            assert!(!is_wrapped_up(other), "{other}");
        }
    }

    /// The recorded chat run whose thinking was wrapped up, its numbered
    /// frames in order: the reply on stdout alone, and the mark a line in
    /// words on stderr.
    #[test]
    fn a_wrapped_up_runs_reply_is_on_stdout_and_its_mark_a_line_on_stderr() {
        let recorded = include_str!("../../../../../contracts/runs/thinking_wrapped_up_chat.txt");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        for event in recorded.split("\n\n") {
            let mut lines = event.lines();
            if lines.next().is_some_and(|line| line.starts_with("id: ")) {
                let data = lines.next().and_then(|l| l.strip_prefix("data: "));
                show_frame(data.expect("a numbered frame's data"), &mut out, &mut err);
            }
        }
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "The cache key ignores the quantity."
        );
        assert_eq!(
            String::from_utf8(err).unwrap(),
            "\n  Thinking wrapped up.\n"
        );
    }

    #[test]
    fn a_snapshot_ends_at_the_last_event_when_asked_and_following_never_does() {
        assert!(!past_snapshot(false, 3, 2));
        assert!(past_snapshot(false, 3, 3));
        assert!(!past_snapshot(true, 3, 3));
        assert!(!past_snapshot(true, 3, 9));
    }
}
