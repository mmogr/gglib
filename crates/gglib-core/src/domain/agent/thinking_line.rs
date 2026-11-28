//! [`ThinkingLine`]: one line that says what a model is thinking about, read
//! from its thinking as it streams.
//!
//! The line is the opening sentence of the newest paragraph, word for word:
//!
//! - A paragraph is the text between blank lines. Text inside a code fence
//!   gives no line.
//! - Only a leading heading or list mark (`#`, `-`, `*`, `•`, `1.`, `1)`) and
//!   a wrapping `**` are dropped. Nothing else is edited.
//! - A sentence ends at `.`, `?` or `!` after a lowercase letter, `)`, `]`,
//!   a backtick or a quote, before a space or the end of its line, so
//!   `rules.py`, `3.8` and `2787.` end none. The end of a line ends one too,
//!   so a sentence that runs to its line's end is known once the line ends.
//! - A sentence of fewer than three words (a word being two or more letters)
//!   is skipped for the one after it, within the paragraph's first three
//!   lines; a paragraph with no longer one gives no line.
//! - A line over 72 characters is cut at its last space before them, with `…`.
//! - At most one new line every four seconds.
//!
//! The rule is the one a reading of 65 Qwen3.8 traces settled on
//! (<https://github.com/mmogr/gglib/issues/2245>). The line is display only:
//! nothing decides anything from it.

use std::time::{Duration, Instant};

use super::events::{AgentEvent, LlmStreamEvent};

/// The least time between two new lines.
const HOLD: Duration = Duration::from_secs(4);

/// The most characters a line keeps before it is cut.
const CUT: usize = 72;

/// How many of a paragraph's lines are looked at for its opening sentence.
const LINES_READ: usize = 3;

/// The line to show while a model thinks, from its thinking as it arrives.
///
/// Fed each piece of one stretch of thinking, with the time it came, and
/// answers with a new line when there is one. It has no timer of its own: a
/// line found sooner than four seconds after the last waits, a newer one taking
/// its place, and goes out with the first piece that comes once the hold has
/// passed.
#[derive(Debug, Default)]
pub struct ThinkingLine {
    openers: Openers,
    /// When the last line went out.
    last: Option<Instant>,
    /// The newest line found that has not gone out.
    waiting: Option<String>,
}

impl ThinkingLine {
    /// Take `piece`, which arrived at `now`: the new line to show, when one
    /// is due.
    pub fn push(&mut self, piece: &str, now: Instant) -> Option<String> {
        if let Some(found) = self.openers.push(piece).pop() {
            self.waiting = Some(found);
        }
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < HOLD)
        {
            return None;
        }
        let line = self.waiting.take()?;
        self.last = Some(now);
        Some(line)
    }

    /// The stretch of thinking ended: the next piece starts a new one, with
    /// no paragraph, fence or hold carried over.
    pub fn restart(&mut self) {
        *self = Self::default();
    }
}

impl AgentEvent {
    /// Whether this event ends a stretch of thinking: answer text, or a tool
    /// call the model has started writing or the loop has started.
    #[must_use]
    pub fn ends_thinking(&self) -> bool {
        match self {
            Self::TextDelta { content } => !content.is_empty(),
            Self::ToolCallWriting(_) | Self::ToolCallStart { .. } => true,
            _ => false,
        }
    }
}

impl LlmStreamEvent {
    /// Whether this piece of a reply ends a stretch of thinking: answer text
    /// or a piece of a tool call.
    #[must_use]
    pub fn ends_thinking(&self) -> bool {
        match self {
            Self::TextDelta { content } => !content.is_empty(),
            Self::ToolCallDelta { .. } => true,
            _ => false,
        }
    }
}

/// Every paragraph's opening sentence, in order, with no hold.
#[derive(Debug, Default)]
struct Openers {
    /// Inside a code fence.
    fenced: bool,
    /// The paragraph has given its line, or has had its three lines.
    settled: bool,
    /// How many of the paragraph's lines of prose have ended.
    prose: usize,
    /// The line still arriving.
    line: Line,
}

/// The line still arriving, and how far its sentences have been read.
#[derive(Debug, Default)]
struct Line {
    /// Its text so far.
    raw: String,
    /// How much of `raw` is in `rest`.
    taken: usize,
    /// The text with its marks dropped, once they are known.
    rest: Option<String>,
    /// Where in `rest` the sentence being read starts.
    start: usize,
    /// Where in `rest` the next possible end of a sentence is.
    scan: usize,
}

impl Openers {
    /// Take `piece`: the lines it completes, oldest first.
    fn push(&mut self, piece: &str) -> Vec<String> {
        let mut found = Vec::new();
        for part in piece.split_inclusive('\n') {
            if let Some(text) = part.strip_suffix('\n') {
                self.line.raw.push_str(text);
                self.end_line(&mut found);
            } else {
                self.line.raw.push_str(part);
                if self.reads_this_line()
                    && self.is_prose(false)
                    && let Some(line) = self.line.read(false)
                {
                    found.push(line);
                    self.settled = true;
                }
            }
        }
        found
    }

    /// Whether the paragraph still looks for its line in this one.
    fn reads_this_line(&self) -> bool {
        !self.fenced && !self.settled && self.prose < LINES_READ
    }

    /// Whether the line is prose: not blank, not a fence, not fenced in.
    /// Until a line has shown it does not open a fence, it is not.
    fn is_prose(&self, complete: bool) -> bool {
        let text = self.line.raw.trim_start();
        let fence = text.starts_with("```") || (!complete && "```".starts_with(text));
        !self.fenced && !text.trim_end().is_empty() && !fence
    }

    fn end_line(&mut self, found: &mut Vec<String>) {
        let text = self.line.raw.trim();
        if text.is_empty() {
            self.settled = false;
            self.prose = 0;
        } else if text.starts_with("```") {
            self.fenced = !self.fenced;
        } else if self.is_prose(true) {
            if self.reads_this_line()
                && let Some(line) = self.line.read(true)
            {
                found.push(line);
                self.settled = true;
            }
            self.prose += 1;
        }
        self.line = Line::default();
    }
}

impl Line {
    /// The line's opening sentence once it is known; `complete` when the line
    /// has ended.
    fn read(&mut self, complete: bool) -> Option<String> {
        self.take(complete)?;
        let rest = self.rest.as_deref().unwrap_or_default();
        let ends: Vec<usize> = rest[self.scan..]
            .char_indices()
            .filter(|&(_, c)| matches!(c, '.' | '?' | '!'))
            .map(|(at, _)| self.scan + at)
            .collect();
        for at in ends {
            let sentence = &rest[self.start..self.start.max(at)];
            let after = rest[at + 1..].chars().next();
            if after.is_none() && !complete {
                self.scan = at;
                return None;
            }
            let ends_here = sentence.chars().next_back().is_some_and(ends_a_sentence)
                && after.is_none_or(char::is_whitespace);
            if ends_here {
                let sentence = &rest[self.start..=at];
                if is_wordy(sentence) {
                    return Some(clip(&clean(sentence)));
                }
                self.start = at + 1;
            }
        }
        self.scan = rest.len();
        if !complete {
            return None;
        }
        let last = rest[self.start..].trim();
        (!last.is_empty() && is_wordy(last)).then(|| clip(&clean(last)))
    }

    /// Bring `rest` up to `raw`: its marks dropped once they are known, and
    /// then each new character as it comes. `None` while they are not.
    fn take(&mut self, complete: bool) -> Option<()> {
        match &mut self.rest {
            Some(rest) => {
                let new = &self.raw[self.taken..];
                rest.push_str(if rest.is_empty() {
                    new.trim_start()
                } else {
                    new
                });
            }
            None => self.rest = Some(drop_marks(&self.raw, complete)?),
        }
        self.taken = self.raw.len();
        if complete && let Some(rest) = &mut self.rest {
            rest.truncate(rest.trim_end().len());
            self.start = self.start.min(rest.len());
            self.scan = self.scan.min(rest.len());
        }
        Some(())
    }
}

/// Whether a sentence may end after `c`.
fn ends_a_sentence(c: char) -> bool {
    c.is_ascii_lowercase() || matches!(c, ')' | ']' | '`' | '"' | '\'')
}

/// Whether `text` has three words, a word being two or more letters.
fn is_wordy(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
        .filter(|word| word.len() >= 2)
        .count()
        >= 3
}

/// A whole sentence with its marks dropped.
fn clean(sentence: &str) -> String {
    drop_marks(sentence, true).unwrap_or_default()
}

/// `text` cut on a word to [`CUT`] characters, with `…`, when it is longer.
fn clip(text: &str) -> String {
    let Some((cut, _)) = text.char_indices().nth(CUT) else {
        return text.to_owned();
    };
    let head = &text[..cut];
    let kept = head.rfind(' ').map_or(head, |space| &head[..space]);
    format!("{kept}…")
}

/// `text` with a leading heading or list mark and a wrapping `**` dropped,
/// and trimmed. `None` while a line still arriving (`complete` false) has
/// not shown what its marks are.
fn drop_marks(text: &str, complete: bool) -> Option<String> {
    let text = if complete {
        text.trim()
    } else {
        text.trim_start()
    };
    let body = after_mark(text, complete)?;
    let unbolded = match body.strip_prefix("**") {
        Some(inner) => match closing_bold(inner) {
            Some(close) => format!("{}{}", &inner[..close], &inner[close + 2..]),
            None if complete => body.to_owned(),
            None => return None,
        },
        None if !complete && "**".starts_with(body) => return None,
        None => body.to_owned(),
    };
    let unbolded = unbolded.trim_start();
    Some(
        if complete {
            unbolded.trim_end()
        } else {
            unbolded
        }
        .to_owned(),
    )
}

/// Where the `**` that closes a bold opening is in `inner`, the text after
/// the opening one: after at least one character.
fn closing_bold(inner: &str) -> Option<usize> {
    let first = inner.chars().next()?.len_utf8();
    inner[first..].find("**").map(|at| first + at)
}

/// `text` after its leading mark and the space after it, or `text` when it
/// has none. `None` while it is too short to say.
fn after_mark(text: &str, complete: bool) -> Option<&str> {
    let (mark, limit): (&dyn Fn(char) -> bool, usize) = match text.chars().next() {
        Some('#') => (&|c| c == '#', 6),
        Some('-' | '*' | '•') => (&|_| false, 0),
        Some(c) if c.is_ascii_digit() => (&|c: char| c.is_ascii_digit(), usize::MAX),
        Some(_) => return Some(text),
        None => return complete.then_some(text),
    };
    let first = text.chars().next().map_or(0, char::len_utf8);
    let run = first
        + text[first..]
            .find(|c: char| !mark(c))
            .unwrap_or(text.len() - first);
    let digits = text.starts_with(|c: char| c.is_ascii_digit());
    let mut end = run;
    if digits {
        match text[run..].chars().next() {
            Some('.' | ')') => end += 1,
            Some(_) => return Some(text),
            None => return complete.then_some(text),
        }
    } else if text.starts_with('#') && run > limit {
        return Some(text);
    }
    match text[end..].chars().next() {
        Some(c) if c.is_whitespace() => {
            let body = text[end..].trim_start();
            (complete || !body.is_empty()).then_some(body)
        }
        Some(_) => Some(text),
        None => complete.then_some(text),
    }
}

#[cfg(test)]
#[path = "thinking_line_tests.rs"]
mod tests;
