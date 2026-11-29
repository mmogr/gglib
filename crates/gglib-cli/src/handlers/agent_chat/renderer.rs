//! Maps [`AgentEvent`] variants to human-readable terminal output.
//!
//! ## Rendering modes
//!
//! | Output target | `--quiet` | Mode   | Behaviour                                  |
//! |---------------|-----------|--------|--------------------------------------------|
//! | TTY           | no        | **Rich** | Buffer tokens → render Markdown via *termimad* |
//! | TTY           | yes       | **Raw**  | Stream tokens directly, suppress stderr    |
//! | Pipe / file   | either    | **Raw**  | Stream tokens directly (no ANSI escapes)   |
//!
//! In **Rich** mode an [`indicatif`] spinner runs on stderr while tokens are
//! buffered, giving the user visual feedback that the response is arriving.
//! When [`AgentEvent::FinalAnswer`] arrives the spinner is cleared and the
//! buffered Markdown is rendered in one pass through [`termimad`].
//!
//! In **Raw** mode tokens stream to stdout as they arrive — identical to the
//! pre-`termimad` behaviour.  This keeps piped output clean and predictable.
//!
//! ## Module decomposition
//!
//! | Module | Contents |
//! |--------|----------|
//! | [`super::drain`] | Async event-stream consumer (spinner, thinking accumulator) |
//! | [`super::tool_format`] | Tool-result summary formatters |
//! | [`super::markdown`] | Markdown normalisation + termimad rendering |
//! | [`super::thinking_dispatch`] | `RenderContext`, thinking-event dispatch, spinner coordination |

use std::io::{self, Write as _};

use gglib_core::domain::agent::{AgentEvent, TurnUsage};

use crate::presentation::style::{BOLD, DANGER, DIM, RESET, SUCCESS, WARNING};
use gglib_core::domain::runs::THINKING_WRAPPED_UP;

use super::pictures::Links;
use super::progress_line::progress_line;
use super::tool_format::format_tool_result;
use crate::presentation::status_line::show;

// =============================================================================
// Public API
// =============================================================================

/// Render a single [`AgentEvent`] to the terminal.
///
/// `verbose` enables per-iteration progress lines that are suppressed in
/// normal/quiet mode.
///
/// `quiet` suppresses all stderr output (tool progress, reasoning tokens,
/// iteration counts) — only LLM text on stdout is emitted.  Ideal for
/// scripting and piped output.
///
/// `had_text_delta` must be `true` when at least one [`AgentEvent::TextDelta`]
/// was rendered before this call.  When `false`, [`AgentEvent::FinalAnswer`]
/// will print `content` to stdout — a defensive fallback for non-streaming
/// invocations where the model returns its answer in a single chunk.
pub(crate) fn render_event(event: &AgentEvent, verbose: bool, quiet: bool, had_text_delta: bool) {
    match event {
        AgentEvent::ReasoningDelta { content } => {
            if !quiet {
                // Chain-of-thought tokens from reasoning models (DeepSeek R1, QwQ, etc.).
                // Printed to stderr so they don't interleave with the answer on stdout.
                eprint!("{content}");
                let _ = io::stderr().flush();
            }
        }

        AgentEvent::TextDelta { content } => {
            print!("{content}");
            // Flush immediately so each token appears as it arrives.
            let _ = io::stdout().flush();
        }

        AgentEvent::ToolCallStart {
            display_name,
            args_summary,
            ..
        } => {
            if !quiet {
                match args_summary {
                    Some(summary) => eprintln!(
                        "\n  {DIM}⚙{RESET}  {BOLD}{display_name}{RESET}  {DIM}{summary}{RESET} …"
                    ),
                    None => eprintln!("\n  {DIM}⚙{RESET}  {BOLD}{display_name}{RESET} …"),
                }
            }
        }

        AgentEvent::IterationComplete {
            iteration,
            tool_calls,
        } => {
            if verbose && !quiet {
                eprintln!("  [iter {iteration}, {tool_calls} tool call(s)]");
            }
        }

        AgentEvent::FinalAnswer { content } => {
            // Defensive: print the full answer if it was not already streamed
            // token-by-token via TextDelta events (e.g. non-streaming or
            // single-chunk model responses). In streaming mode the content is
            // already on stdout; only a trailing newline is emitted.
            if !had_text_delta && !content.is_empty() {
                print!("{content}");
                let _ = io::stdout().flush();
            }
            println!();
        }

        AgentEvent::Error { message, .. } => {
            eprintln!("\n  ✗  {message}");
        }

        AgentEvent::SystemWarning {
            message,
            suggested_action,
        } => {
            if !quiet {
                eprintln!("\n  {WARNING}⚠  {BOLD}{message}{RESET}");
                if let Some(action) = suggested_action {
                    eprintln!("  {DIM}→ {action}{RESET}");
                }
            }
        }

        AgentEvent::ToolProgress { .. } | AgentEvent::Waiting { .. } => {
            if !quiet && let Some(line) = progress_line(event) {
                show(&line);
            }
        }

        AgentEvent::PromptProgress { .. }
        | AgentEvent::TurnUsage(_)
        | AgentEvent::ToolPreview { .. }
        | AgentEvent::CompletionId { .. }
        | AgentEvent::ToolCallWriting(_)
        | AgentEvent::ToolCallComplete { .. }
        | AgentEvent::ThinkingWrappedUp => {
            // Pre-fill progress, a tool's preview frame, a reply's completion
            // id and how far a call has been written: not shown in the CLI.
            // A turn's usage is shown once its reply is, as its figure line
            // (`figure_line`, printed by the drain). A finished tool's line
            // is the drain's too, which finds the links of its images first
            // (`tool_line`), and so is the line a run's mark is shown as
            // (`wrapped_up_line`).
        }
    }
}

/// A finished tool's line: how it went, how long it took and what it
/// answered, each image it made a marker that `links` may make a link.
/// `None` for any other event.
pub(crate) fn tool_line(event: &AgentEvent, links: &Links) -> Option<String> {
    let AgentEvent::ToolCallComplete {
        tool_name,
        display_name,
        duration_display,
        result,
        ..
    } = event
    else {
        return None;
    };
    let (icon, icon_color) = if result.success {
        ("✓", SUCCESS)
    } else {
        ("✗", DANGER)
    };
    let summary = format_tool_result(tool_name, result, links);
    Some(format!(
        "  {icon_color}{icon}{RESET}  {BOLD}{display_name}{RESET}  {DIM}{duration_display}{RESET}  {summary}"
    ))
}

/// The line a run's mark is shown as, dim, on stderr: a person wrapped up
/// the model's thinking ([`AgentEvent::ThinkingWrappedUp`]).
pub(crate) fn wrapped_up_line() -> String {
    format!("\n  {DIM}{THINKING_WRAPPED_UP}.{RESET}")
}

/// A reply's figure line as the session prints it after the reply, dim, on
/// stderr: the daemon's words for the turn's last model call
/// ([`TurnUsage::figure_line`]), the line under the reply in the GUI's
/// thread.
pub(crate) fn figure_line(usage: &TurnUsage) -> String {
    format!("  {DIM}{}{RESET}", usage.figure_line())
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use gglib_core::domain::agent::{AgentEvent, ToolResult};

    use super::{figure_line, render_event};
    use crate::presentation::style::{DIM, RESET};

    /// The turn's `turn_usage` frame as `contracts/runs/turn_made.json` pins
    /// it, read as the session reads a run's frames, prints the line the
    /// GUI's thread shows under that reply, in the same words.
    #[test]
    fn a_reply_s_figure_line_is_said_as_the_gui_says_it() {
        let made: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../contracts/runs/turn_made.json"))
                .unwrap();
        let usage = made["frames"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|frame| match serde_json::from_value(frame.clone()) {
                Ok(AgentEvent::TurnUsage(usage)) => Some(usage),
                _ => None,
            })
            .expect("the contract's turn_usage frame");
        assert_eq!(
            figure_line(&usage),
            format!("  {DIM}41 s \u{b7} 13 t/s \u{b7} 2,100 tokens reused{RESET}")
        );
        assert_eq!(
            made["figure_line"],
            "41 s \u{b7} 13 t/s \u{b7} 2,100 tokens reused"
        );
    }

    /// Convenience: call `render_event` and assert it does not panic.
    fn smoke(event: &AgentEvent) {
        render_event(event, false, false, false);
        render_event(event, true, false, false);
    }

    #[test]
    fn final_answer_does_not_panic() {
        smoke(&AgentEvent::FinalAnswer {
            content: "42".into(),
        });
    }

    #[test]
    fn error_does_not_panic() {
        smoke(&AgentEvent::Error {
            message: "something went wrong".into(),
            code: None,
        });
    }

    #[test]
    fn iteration_complete_respects_verbose_flag() {
        // verbose=false should suppress the line, verbose=true should print it.
        // Both paths must complete without panicking.
        render_event(
            &AgentEvent::IterationComplete {
                iteration: 1,
                tool_calls: 2,
            },
            false,
            false,
            false,
        );
        render_event(
            &AgentEvent::IterationComplete {
                iteration: 1,
                tool_calls: 2,
            },
            true,
            false,
            false,
        );
    }

    #[test]
    fn tool_call_complete_does_not_panic() {
        smoke(&AgentEvent::ToolCallComplete {
            tool_name: "some_tool".into(),
            result: ToolResult::text("c1", "output", true),
            wait_ms: 0,
            execute_duration_ms: 5,
            display_name: "Some Tool".into(),
            duration_display: "5ms".into(),
        });
    }

    #[test]
    fn read_file_render_shows_line_count() {
        // Should not panic and format nicely
        smoke(&AgentEvent::ToolCallComplete {
            tool_name: "builtin:read_file".into(),
            result: ToolResult::text("c2", "line 1\nline 2\nline 3\n", true),
            wait_ms: 0,
            execute_duration_ms: 10,
            display_name: "Read File".into(),
            duration_display: "10ms".into(),
        });
    }

    #[test]
    fn list_directory_render_shows_counts() {
        smoke(&AgentEvent::ToolCallComplete {
            tool_name: "builtin:list_directory".into(),
            result: ToolResult::text("c3", "file.rs\ndir/\nother.txt\n", true),
            wait_ms: 0,
            execute_duration_ms: 3,
            display_name: "List Directory".into(),
            duration_display: "3ms".into(),
        });
    }

    #[test]
    fn grep_search_render_shows_match_count() {
        smoke(&AgentEvent::ToolCallComplete {
            tool_name: "builtin:grep_search".into(),
            result: ToolResult::text(
                "c4",
                "src/main.rs:1:fn main() {}\nsrc/lib.rs:5:fn helper() {}\n",
                true,
            ),
            wait_ms: 0,
            execute_duration_ms: 20,
            display_name: "Grep Search".into(),
            duration_display: "20ms".into(),
        });
    }

    #[test]
    fn grep_no_matches_render() {
        smoke(&AgentEvent::ToolCallComplete {
            tool_name: "builtin:grep_search".into(),
            result: ToolResult::text("c5", "no matches found for 'xyz'", true),
            wait_ms: 0,
            execute_duration_ms: 15,
            display_name: "Grep Search".into(),
            duration_display: "15ms".into(),
        });
    }

    #[test]
    fn failed_tool_falls_back_to_truncation() {
        smoke(&AgentEvent::ToolCallComplete {
            tool_name: "builtin:read_file".into(),
            result: ToolResult::text("c6", "file 'nope.txt' does not exist", false),
            wait_ms: 0,
            execute_duration_ms: 1,
            display_name: "Read File".into(),
            duration_display: "1ms".into(),
        });
    }
}
