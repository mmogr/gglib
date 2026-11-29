//! Thinking-event dispatch and spinner coordination for [`super::renderer`].
//!
//! [`RenderContext`] bundles the mutable state shared across the drain loop;
//! [`emit_reasoning`] and [`emit_content`] handle reasoning-vs-content
//! presentation (banner toggling, buffering, spinner suspension).

use std::io::{self, Write as _};

use indicatif::ProgressBar;

use crate::presentation::style;

// =============================================================================
// Render context
// =============================================================================

/// Mutable state carried through the event-drain loop.
///
/// Grouping these fields into a struct keeps function signatures short and
/// makes it easy to pass the entire rendering context to helpers without
/// repeating six parameters.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent terminal and mode facts the drain loop reads, not a state machine"
)]
pub(super) struct RenderContext {
    /// Buffered content tokens (Rich mode only).
    pub buf: String,
    /// Raw mode: text was written since the last break ([`end_text`]).
    pub unbroken: bool,
    /// Whether we are currently inside a thinking banner.
    pub in_thinking: bool,
    /// Active spinner (Rich mode only, created on first content token).
    pub spinner: Option<ProgressBar>,
    /// Rich mode enabled (TTY + not quiet).
    pub rich: bool,
    /// Whether stderr is a TTY (controls thinking banners).
    pub stderr_tty: bool,
    /// Quiet mode — suppresses all stderr output.
    pub quiet: bool,
}

impl RenderContext {
    pub(super) fn new(rich: bool, stderr_tty: bool, quiet: bool) -> Self {
        Self {
            buf: String::new(),
            unbroken: false,
            in_thinking: false,
            spinner: None,
            rich,
            stderr_tty,
            quiet,
        }
    }
}

// =============================================================================
// Reasoning / content emission
// =============================================================================

/// Emit a reasoning chunk: open the "Thinking" banner if needed, then write
/// the text to stderr (suspending the spinner so it doesn't collide with the
/// progress line).
pub(super) fn emit_reasoning(ctx: &mut RenderContext, text: &str) {
    if ctx.quiet {
        return;
    }
    open_thinking(ctx);
    suspend_eprint(ctx.spinner.as_ref(), text);
}

/// What a reply writes: its text to stdout, a finished tool's line and
/// pictures to stderr.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Said<'a> {
    /// Rich mode: a finished block of Markdown, rendered whole.
    Block(&'a str),
    /// Raw mode: text as it arrives, written as it is.
    Raw(&'a str),
    /// A finished tool's line, for stderr.
    ToolLine(&'a str),
    /// What draws the pictures a tool made, for stderr after its line.
    Picture(&'a str),
    /// The line a run's mark is shown as, for stderr: a person wrapped up
    /// the model's thinking.
    Mark(&'a str),
}

/// Where a reply's [`Said`] goes: the terminal, or a test's record of it.
pub(super) type Out<'a> = &'a mut (dyn FnMut(Said<'_>) + Send);

/// Emit a content chunk: close any open "Thinking" banner, then either
/// buffer the text (Rich mode) or write it to `out` as it is (Raw mode).
pub(super) fn emit_content(ctx: &mut RenderContext, text: &str, out: Out<'_>) {
    close_thinking(ctx);
    if ctx.rich {
        ctx.buf.push_str(text);
        if ctx.spinner.is_none() {
            ctx.spinner = Some(style::make_spinner());
        }
        if let Some(sp) = &ctx.spinner {
            sp.set_message(format!("Receiving\u{2026} ({} bytes)", ctx.buf.len()));
        }
    } else {
        out(Said::Raw(text));
        ctx.unbroken = true;
    }
}

/// End the text of a message that goes on to call a tool, so the tool's
/// lines have the terminal to themselves and the reply after it stands
/// apart. Rich mode stops the spinner and hands `out` what was buffered, as
/// a block; Raw mode ends the line and leaves one blank. With no text since
/// the last end it does nothing.
pub(super) fn end_text(ctx: &mut RenderContext, out: Out<'_>) {
    if let Some(sp) = ctx.spinner.take() {
        sp.finish_and_clear();
    }
    if ctx.rich {
        let text = std::mem::take(&mut ctx.buf);
        if !text.trim().is_empty() {
            out(Said::Block(&text));
        }
    } else if ctx.unbroken {
        out(Said::Raw("\n\n"));
        ctx.unbroken = false;
    }
}

// =============================================================================
// Spinner / thinking helpers
// =============================================================================

/// Run a closure, temporarily suspending the spinner (if active) so its
/// progress line does not collide with the output.
pub(super) fn suspend_or_run(spinner: Option<&ProgressBar>, f: impl FnOnce()) {
    if let Some(sp) = spinner {
        sp.suspend(f);
    } else {
        f();
    }
}

/// Print to stderr, temporarily suspending the spinner (if active) so the
/// output does not collide with the progress line.
fn suspend_eprint(spinner: Option<&ProgressBar>, text: &str) {
    suspend_or_run(spinner, || {
        eprint!("{text}");
        let _ = io::stderr().flush();
    });
}

/// Open a "Thinking" banner on stderr if not already in thinking mode.
///
/// The spinner is stopped before printing the banner so that its 80 ms
/// steady-tick does not interleave with per-token `eprint!` calls,
/// which would produce garbled output like `word⠴ Receiving…`.
/// The spinner is recreated automatically on the next `ContentDelta`.
fn open_thinking(ctx: &mut RenderContext) {
    if !ctx.in_thinking && ctx.stderr_tty {
        if let Some(sp) = ctx.spinner.take() {
            sp.finish_and_clear();
        }
        style::print_thinking_banner();
        ctx.in_thinking = true;
    }
}

/// Close an open "Thinking" banner on stderr.
pub(super) fn close_thinking(ctx: &mut RenderContext) {
    if ctx.in_thinking && ctx.stderr_tty {
        suspend_or_run(ctx.spinner.as_ref(), style::print_banner_close);
        ctx.in_thinking = false;
    }
}
