//! The environment a chat template renders in: minijinja set to behave as
//! the pinned llama-server's own Jinja engine (`common/jinja/`) where a chat
//! template can tell the difference.

use std::fmt::Write as _;

use chrono::{DateTime, Local};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, UndefinedBehavior};

use super::{RenderError, tojson};
use crate::template_env::base_env;

/// The name the one template is compiled under.
pub(super) const NAME: &str = "chat";

/// The longest `strftime_now` result llama's 100-byte buffer holds, less
/// its terminating NUL (`common/jinja/value.cpp:429-440`).
const STRFTIME_MAX: usize = 99;

/// `source` compiled in an environment whose `strftime_now` reads `now`.
///
/// Blocks are trimmed and left-stripped (`common/jinja/lexer.cpp:112-118`);
/// `\r\n` and `\r` read as `\n` (`lexer.cpp:43-51`), and one trailing
/// newline is dropped, minijinja's default as it is llama's
/// (`lexer.cpp:53-57`). llama looks for that newline in the source before
/// it reads `\r` as `\n`, so a source ending in a lone `\r` keeps a
/// trailing `\n` there and loses it here. An attribute of an undefined
/// value is undefined rather than an error
/// (`common/jinja/runtime.cpp:877-879`). Nothing is escaped. A `generation`
/// or `endgeneration` tag does nothing, as in llama
/// ([`without_generation_tags`]).
pub(super) fn environment(
    source: &str,
    now: DateTime<Local>,
) -> Result<Environment<'static>, RenderError> {
    let mut env = base_env();
    env.set_undefined_behavior(UndefinedBehavior::Chainable);
    env.set_trim_blocks(true);
    env.set_lstrip_blocks(true);
    env.set_auto_escape_callback(|_| AutoEscape::None);
    env.add_filter("tojson", tojson::tojson);
    env.add_function("tojson", tojson::tojson);
    env.add_function("strftime_now", move |format: String| strftime(now, &format));
    let source = source.replace("\r\n", "\n").replace('\r', "\n");
    env.add_template_owned(NAME, without_generation_tags(&source))?;
    Ok(env)
}

/// `source` with each `{% generation %}` and `{% endgeneration %}` tag made
/// a statement minijinja compiles and that does nothing, the tag's own
/// whitespace marks kept.
///
/// The pair is Hugging Face's mark around the text a model generates, and
/// minijinja refuses it as an unknown statement. llama reads either word as
/// a statement that does nothing (`common/jinja/parser.cpp:219-223` at
/// `b12774`), so only the tag's whitespace marks act, and neither needs the
/// other. A tag with anything after the word is left as it is, and does not
/// compile here as it does not in llama. The words are found by their tag
/// alone: one written inside a string, a comment or a raw block is
/// rewritten too.
fn without_generation_tags(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find("{%") {
        let (before, tag) = rest.split_at(at);
        out.push_str(before);
        if let Some((open, close, len)) = generation_tag(tag) {
            let _ = write!(out, "{{%{open} if false -%}}{{%- endif {close}%}}");
            rest = &tag[len..];
        } else {
            out.push_str("{%");
            rest = &tag[2..];
        }
    }
    out.push_str(rest);
    out
}

/// For `tag`, which starts at a `{%`: its opening and closing whitespace
/// marks and its length, when it is a whole `generation` or `endgeneration`
/// tag and nothing more.
///
/// Read forward from the `{%`, so a source of many unclosed `{%` costs each
/// one a few bytes and not a search of all that follows it.
fn generation_tag(tag: &str) -> Option<(&str, &str, usize)> {
    let is_mark = |c: char| c == '-' || c == '+';
    let spaces = |c: char| c.is_ascii_whitespace();
    let rest = &tag[2..];
    let (open, rest) = rest.split_at(usize::from(rest.starts_with(is_mark)));
    let rest = rest.trim_start_matches(spaces);
    let rest = rest
        .strip_prefix("endgeneration")
        .or_else(|| rest.strip_prefix("generation"))?;
    let rest = rest.trim_start_matches(spaces);
    let (close, rest) = rest.split_at(usize::from(rest.starts_with(is_mark)));
    let rest = rest.strip_prefix("%}")?;
    Some((open, close, tag.len() - rest.len()))
}

/// `now` in local time through `format`, refused where llama's `strftime`
/// fails: an empty result, or one longer than its 100-byte buffer holds.
/// A specifier outside the common set (`%Y`, `%m`, `%d`, `%b`, `%B`, ...)
/// is read as chrono reads it, not as libc does: chrono refuses `%Q`,
/// which libc writes as `Q`.
pub(super) fn strftime(now: DateTime<Local>, format: &str) -> Result<String, Error> {
    let failed = || {
        Error::new(
            ErrorKind::InvalidOperation,
            "strftime_now: failed to format time",
        )
    };
    let mut written = String::new();
    write!(written, "{}", now.format(format)).map_err(|_| failed())?;
    if written.is_empty() || written.len() > STRFTIME_MAX {
        return Err(failed());
    }
    Ok(written)
}

#[cfg(test)]
#[path = "generation_tag_tests.rs"]
mod generation_tag_tests;
