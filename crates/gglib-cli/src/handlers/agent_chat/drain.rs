//! Async event-stream consumer for the agentic chat loop.
//!
//! [`drain_event_stream`] pulls [`AgentEvent`]s from a
//! [`tokio::sync::mpsc::UnboundedReceiver`], fed from a daemon run's frames
//! (`super::turn`), and renders each event through the
//! [`super::renderer`] and [`super::thinking_dispatch`] modules.
//!
//! llama-server splits reasoning from the answer upstream, so this drain
//! only consumes already-typed [`AgentEvent::ReasoningDelta`] /
//! [`AgentEvent::TextDelta`] events.

use std::io::{self, IsTerminal, Write as _};

use gglib_core::domain::agent::{AgentEvent, TurnUsage};
use tokio::sync::mpsc;

use super::markdown::render_markdown;
use super::pictures::{Links, Pictures};
use super::renderer::{figure_line, render_event, tool_line, wrapped_up_line};
use super::thinking_dispatch::{
    Out, RenderContext, Said, close_thinking, emit_content, emit_reasoning, end_text,
    suspend_or_run,
};
use crate::presentation::status_line;

/// Drain `rx` until the channel closes or a [`AgentEvent::FinalAnswer`]
/// arrives, rendering each event. Nothing is saved here: the daemon saves
/// the run's turn as it runs it.
///
/// Returns `true` only when the turn completed with a [`AgentEvent::FinalAnswer`]
/// event.  Returns `false` when the channel closes without one (e.g. the loop
/// hit max iterations or stagnated).  Cancellation (Ctrl+C) is handled by the
/// caller via `tokio::select!`; this function only renders.
///
/// When stdout is a TTY and `quiet` is `false`, tokens are buffered and
/// rendered through [`termimad`] on completion (Rich mode).  An
/// [`indicatif`] spinner runs on stderr while buffering.  In all other
/// cases tokens stream to stdout as they arrive (Raw mode).
///
/// Reasoning tokens (already classified upstream into
/// [`AgentEvent::ReasoningDelta`]) are routed to stderr through a
/// "Thinking" banner; content tokens go to stdout. Once the reply is shown,
/// its figure line follows on stderr, unless `quiet`.
///
pub(crate) async fn drain_event_stream(
    rx: &mut mpsc::UnboundedReceiver<AgentEvent>,
    verbose: bool,
    quiet: bool,
    pictures: Option<&Pictures<'_>>,
) -> bool {
    let rich = !quiet && io::stdout().is_terminal();
    let stderr_tty = io::stderr().is_terminal();
    let mut ctx = RenderContext::new(rich, stderr_tty, quiet);
    drain(rx, verbose, &mut ctx, pictures, &mut to_terminal).await
}

/// A reply's text on stdout, a block through the Markdown renderer and raw
/// text as it is; a finished tool's line, and its pictures, and a run's
/// mark, on stderr.
fn to_terminal(said: Said<'_>) {
    match said {
        Said::Block(text) => render_markdown(text),
        Said::Raw(text) => {
            print!("{text}");
            let _ = io::stdout().flush();
        }
        Said::ToolLine(line) | Said::Mark(line) => eprintln!("{line}"),
        Said::Picture(drawn) => {
            eprint!("{drawn}");
            let _ = io::stderr().flush();
        }
    }
}

/// [`drain_event_stream`] in the mode `ctx` names, what the reply writes
/// going to `out`.
async fn drain(
    rx: &mut mpsc::UnboundedReceiver<AgentEvent>,
    verbose: bool,
    ctx: &mut RenderContext,
    pictures: Option<&Pictures<'_>>,
    out: Out<'_>,
) -> bool {
    let (rich, quiet) = (ctx.rich, ctx.quiet);
    let mut had_text = false;
    // A progress line is on stderr, unfinished, until the next other event
    // wipes it.
    let mut progress_showing = false;
    let mut figures = ReplyFigures::default();

    while let Some(event) = rx.recv().await {
        let is_progress = matches!(
            event,
            AgentEvent::ToolProgress { .. } | AgentEvent::Waiting { .. }
        );
        if progress_showing && !is_progress && !matches!(event, AgentEvent::ToolPreview { .. }) {
            status_line::wipe();
            progress_showing = false;
        }
        progress_showing |= is_progress && !quiet;
        match &event {
            // ── Content tokens ───────────────────────────────────────
            AgentEvent::TextDelta { content } => {
                had_text = true;
                emit_content(ctx, content, out);
            }

            // ── Structured reasoning (already classified upstream) ───
            AgentEvent::ReasoningDelta { content } => {
                emit_reasoning(ctx, content);
            }

            // ── Turn complete ────────────────────────────────────────
            AgentEvent::FinalAnswer { content } => {
                close_thinking(ctx);

                // Stop spinner before rendering.
                if let Some(sp) = ctx.spinner.take() {
                    sp.finish_and_clear();
                }

                // Render the final output.
                if rich {
                    let text = if ctx.buf.is_empty() {
                        content.as_str()
                    } else {
                        &ctx.buf
                    };
                    if !text.is_empty() {
                        out(Said::Block(text));
                    }
                } else {
                    // Raw mode: defensive fallback for non-streaming responses.
                    if !had_text && !content.is_empty() {
                        out(Said::Raw(content));
                    }
                    out(Said::Raw("\n"));
                }

                if let Some(line) = figures.line(quiet) {
                    eprintln!("{line}");
                }
                return true;
            }

            AgentEvent::TurnUsage(usage) => {
                close_thinking(ctx);
                figures.saw(usage);
            }

            // ── A person wrapped up the model's thinking ─────────────
            AgentEvent::ThinkingWrappedUp => show_mark(ctx, out),

            // ── A finished tool ──────────────────────────────────────
            AgentEvent::ToolCallComplete { result, .. } => {
                close_thinking(ctx);
                if !quiet {
                    // Each image the tool made is copied where a link can
                    // open it, on a terminal that opens links, and drawn
                    // under the line on one that draws pictures.
                    let (links, drawn) = match pictures {
                        Some(pictures) => (
                            pictures.links(&result.images).await,
                            pictures.drawn(&result.images).await,
                        ),
                        None => (Links::default(), String::new()),
                    };
                    if let Some(line) = tool_line(&event, &links) {
                        suspend_or_run(ctx.spinner.as_ref(), || {
                            out(Said::ToolLine(&line));
                            if !drawn.is_empty() {
                                out(Said::Picture(&drawn));
                            }
                        });
                    }
                }
            }

            // ── Tool / progress / error events ───────────────────────
            _ => {
                close_thinking(ctx);
                // A message's text is over once its tool starts, or its
                // round ends with none started: shown now, apart from the
                // reply after the tool, and its spinner stopped so the
                // tool's progress line is the only thing redrawn.
                if matches!(
                    event,
                    AgentEvent::ToolCallStart { .. } | AgentEvent::IterationComplete { .. }
                ) {
                    end_text(ctx, out);
                }
                suspend_or_run(ctx.spinner.as_ref(), || {
                    render_event(&event, verbose, quiet, had_text);
                });
            }
        }
    }

    // Channel closed without a FinalAnswer — the loop ended with an error
    // (max iterations, stagnation, etc.).
    close_thinking(ctx);
    if let Some(sp) = ctx.spinner.take() {
        sp.finish_and_clear();
    }
    if rich && !ctx.buf.is_empty() {
        out(Said::Block(&ctx.buf));
    }
    false
}

/// A run's mark: the thinking it ended is over, and its line goes to `out`,
/// unless `--quiet`.
fn show_mark(ctx: &mut RenderContext, out: Out<'_>) {
    close_thinking(ctx);
    if !ctx.quiet {
        let line = wrapped_up_line();
        suspend_or_run(ctx.spinner.as_ref(), || out(Said::Mark(&line)));
    }
}

/// Which of a reply's figures it prints after itself, and whether.
///
/// A turn that called tools made one model call per tool round, each with
/// its usage; the reply's figure line is its last call's, as the GUI's is.
#[derive(Default)]
pub(super) struct ReplyFigures {
    last: Option<TurnUsage>,
}

impl ReplyFigures {
    /// A model call's usage, as it arrives: the newest replaces the one before.
    pub(super) fn saw(&mut self, usage: &TurnUsage) {
        self.last = Some(usage.clone());
    }

    /// The line to print after the reply: none under `--quiet`, and none for
    /// a reply whose calls sent no usage.
    pub(super) fn line(&self, quiet: bool) -> Option<String> {
        if quiet {
            return None;
        }
        self.last.as_ref().map(figure_line)
    }
}

#[cfg(test)]
#[path = "drain_tests.rs"]
mod tests;
