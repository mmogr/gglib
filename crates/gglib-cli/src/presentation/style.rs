//! ANSI terminal colour and style constants and presentation factories.
//!
//! Centralised source of truth for all escape sequences used by CLI output.
//! Import with `use crate::presentation::style::*;` in handler modules.

use std::time::Duration;

use crossterm::style::{Attribute, Color};
use indicatif::{ProgressBar, ProgressStyle};
use termimad::{CompoundStyle, LineStyle, MadSkin, StyledChar};

/// Green — success states, installed dependencies, GPU detected.
pub(crate) const SUCCESS: &str = "\x1b[32m";
/// Red — error states, missing required dependencies. Reserved for actual
/// failure; an idle/stopped state is not a failure — use MUTED.
pub(crate) const DANGER: &str = "\x1b[31m";
/// Yellow — warnings, optional missing items.
pub(crate) const WARNING: &str = "\x1b[33m";
/// Blue — informational labels, commands, headings.
pub(crate) const INFO: &str = "\x1b[34m";
/// Grey — idle/stopped states, which are not failures, and secondary notes
/// such as the benchmark report's. Mirrors --color-offline in the GUI's
/// variables.css.
pub(crate) const MUTED: &str = "\x1b[90m";
/// Bold — emphasis, table headers.
pub(crate) const BOLD: &str = "\x1b[1m";
/// Dim — reduced intensity (thinking blocks).
pub(crate) const DIM: &str = "\x1b[2m";
/// Resets all attributes.
pub(crate) const RESET: &str = "\x1b[0m";

/// Build the [`MadSkin`] a reply is drawn with, readable on a light terminal
/// and on a dark one.
///
/// Bold and italic keep the terminal's own text colour. Headings and code take
/// normal colours of the terminal's palette, and no background is set behind
/// them. Code blocks have a 2-column left margin.
pub(crate) fn get_markdown_skin() -> MadSkin {
    let mut skin = MadSkin::default();
    skin.set_headers_fg(Color::DarkCyan);
    for h in &mut skin.headers {
        h.add_attr(Attribute::Bold);
    }

    // Replaced whole: termimad's own code styles carry a fixed background,
    // which setting a foreground leaves in place.
    skin.inline_code = CompoundStyle::with_fg(Color::DarkCyan);
    skin.code_block = LineStyle::default();
    skin.code_block.set_fg(Color::DarkGreen);
    skin.code_block.left_margin = 2;

    // Drawn in a table cell that starts with `* `; a list's own markers are
    // `-` by the time termimad reads them.
    skin.bullet = StyledChar::from_fg_char(Color::DarkCyan, '•');
    skin
}

// ─────────────────────────────────────────────────────────────────────────────
// Banners
// ─────────────────────────────────────────────────────────────────────────────

/// Print a styled banner to stderr and enter DIM mode for body text.
///
/// ```text
///   ╭─ ℹ️  Info ─────────────────────────╮
///   (body text appears dimmed)
///   ╰───────────────────────────────────────╯
/// ```
///
/// The border is rendered in [`INFO`] blue, then DIM is activated so that
/// subsequent output renders in reduced intensity.  Call
/// [`print_banner_close`] when the body is complete.
///
/// All output goes to **stderr** so that stdout remains clean for piped
/// command output.
pub(crate) fn print_info_banner(label: &str, emoji: &str) {
    // "  ╭─ {emoji} {label} " = fixed prefix; fill the rest with ─ up to
    // column 42 (banner width), then close with ╮.
    let prefix = format!("  \u{256d}\u{2500} {emoji} {label} ");
    let fill_len = 42usize.saturating_sub(prefix.chars().count());
    let fill = "\u{2500}".repeat(fill_len);
    eprintln!("\n{INFO}{prefix}{fill}\u{256e}{RESET}");
    eprint!("{DIM}");
}

/// Print the bottom border of a banner and reset all ANSI attributes.
///
/// ```text
///   ╰───────────────────────────────────────╯
/// ```
pub(crate) fn print_banner_close() {
    // 39 = banner width (42) minus the 3-char "  ╰" prefix.
    let fill = "\u{2500}".repeat(39);
    eprintln!("{RESET}\n{INFO}  \u{2570}{fill}\u{256f}{RESET}");
}

/// Print the thinking-block banner and enter DIM mode on stderr.
///
/// Equivalent to [`print_info_banner`] with label "Thinking" and 💭 emoji.
pub(crate) fn print_thinking_banner() {
    print_info_banner("Thinking", "\u{1f4ad}");
}

// ─────────────────────────────────────────────────────────────────────────────
// Spinners
// ─────────────────────────────────────────────────────────────────────────────

/// Create a new spinner on stderr for the buffering phase.
///
/// Used by the Rich-mode rendering path to show progress while tokens are
/// being received.
pub(crate) fn make_spinner() -> ProgressBar {
    let sp = ProgressBar::new_spinner();
    sp.set_style(
        ProgressStyle::default_spinner()
            .template("{spinner:.cyan} {msg}")
            .expect("valid spinner template"),
    );
    sp.enable_steady_tick(Duration::from_millis(80));
    sp.set_message("Receiving…");
    sp
}

#[cfg(test)]
#[path = "style_tests.rs"]
mod tests;
