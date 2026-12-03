//! What a chat request asks of its template beyond the messages, read the
//! way llama-server reads it (`oaicompat_chat_params_parse`,
//! `tools/server/server-common.cpp:1625-1661` at `b12774`), and the one
//! mapping that is gglib's own: a reasoning budget of zero renders with
//! thinking off.

use std::borrow::Cow;
use std::collections::BTreeMap;

use gglib_core::request_pipeline::budget_turns_thinking_off;
use minijinja::Value as JinjaValue;
use serde_json::{Map, Value};

use super::RenderError;

/// A chat request's template kwargs, and the `enable_thinking` they and the
/// request's reasoning fields come to.
///
/// [`ChatKwargs::default`] is what llama-server holds for a request that
/// asks nothing, as gglib launches it (neither `--reasoning` nor
/// `--[no-]reasoning-preserve`): the kwarg `preserve_reasoning: true`
/// (`common/arg.cpp:981-984` at `b12774`) and thinking on.
///
/// With no `enable_thinking` in the request llama-server takes whether its
/// own analysis of the template finds a reasoning block
/// (`tools/server/server-context.cpp:1727-1728` at `b12774`), an analysis gglib does
/// not reproduce, so `true` stands in. Of the templates llama.cpp bundles
/// at the pin that read the flag and that minijinja compiles, that gives
/// llama-server's prompt for all but Apertus-8B-Instruct, whose flag
/// changes its system turn rather than a reasoning block. A request that
/// says `enable_thinking` renders as llama-server renders it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatKwargs {
    enable_thinking: bool,
    kwargs: Map<String, Value>,
    /// The request's `reasoning_effort` was `"none"`.
    none_asked: bool,
}

impl Default for ChatKwargs {
    fn default() -> Self {
        let mut kwargs = Map::new();
        kwargs.insert("preserve_reasoning".to_owned(), Value::Bool(true));
        Self {
            enable_thinking: true,
            kwargs,
            none_asked: false,
        }
    }
}

impl ChatKwargs {
    /// What the chat completion `body` asks of its template.
    ///
    /// `chat_template_kwargs` are laid over the defaults, and a boolean
    /// `enable_thinking` among them sets the flag; a string one is refused,
    /// as llama-server refuses it. `reasoning_effort: "none"` turns thinking
    /// off, and another effort becomes the `reasoning_effort` kwarg. As
    /// llama-server does (`tools/server/server-common.cpp:1646-1653` at
    /// `b12774`), `"none"` is also the `reasoning_effort` kwarg of a template
    /// whose levels list `none`
    /// ([`ChatTemplate::reasoning_effort_levels`](super::ChatTemplate::reasoning_effort_levels)),
    /// and no kwarg of any other, since some templates raise on it: which it
    /// is waits for the template, in [`render_chat`](super::render_chat). A
    /// request through the request pipeline carries no `"none"`: the pipeline
    /// reads it as a budget of `0`.
    ///
    /// Then gglib's own rule: a `reasoning_budget_tokens` (or
    /// `thinking_budget_tokens`) of 0 renders with thinking off, over
    /// anything else the request says. llama-server alone keeps the thinking
    /// prompt and ends the thinking at its sampler
    /// (`tools/server/server-common.cpp:1672-1687` at `b12774`); gglib's in-process
    /// engine has no such sampler, so the budget is honoured here. Which
    /// budget is `0` is the request pipeline's
    /// [`budget_turns_thinking_off`], whose stage sends llama-server
    /// `enable_thinking: false` for the same requests, so the two engines
    /// render one request alike.
    pub fn from_request(body: &Value) -> Result<Self, RenderError> {
        let mut read = Self::default();
        if let Some(asked) = body.get("chat_template_kwargs").and_then(Value::as_object) {
            for (key, value) in asked {
                read.kwargs.insert(key.clone(), value.clone());
            }
        }
        match read.kwargs.get("enable_thinking") {
            Some(Value::Bool(on)) => read.enable_thinking = *on,
            Some(Value::String(_)) => {
                return Err(RenderError::Request(
                    "invalid type for \"enable_thinking\" (expected boolean, got string)"
                        .to_owned(),
                ));
            }
            _ => {}
        }
        match body.get("reasoning_effort").and_then(Value::as_str) {
            Some("none") => {
                read.enable_thinking = false;
                read.kwargs.remove("reasoning_effort");
                read.none_asked = true;
            }
            Some(effort) if !effort.is_empty() => {
                read.kwargs
                    .insert("reasoning_effort".to_owned(), Value::from(effort));
            }
            _ => {}
        }
        if budget_turns_thinking_off(body) {
            read.enable_thinking = false;
            read.kwargs
                .insert("enable_thinking".to_owned(), Value::Bool(false));
        }
        Ok(read)
    }

    /// Whether the template is asked to think, before the kwargs are laid
    /// over it.
    pub fn enable_thinking(&self) -> bool {
        self.enable_thinking
    }

    /// The kwargs, each given to the template as a variable of its name. The
    /// request's own `reasoning_effort: "none"` is not among them: whether it
    /// is one depends on the template. A `"none"` the request wrote inside
    /// its `chat_template_kwargs` is a kwarg like any other, as llama-server
    /// reads it.
    pub fn kwargs(&self) -> &Map<String, Value> {
        &self.kwargs
    }

    /// The kwargs a template is given: [`kwargs`](Self::kwargs), and
    /// `reasoning_effort: "none"` with them when the request asked for
    /// `"none"` and the template `lists_none`, which is asked only then.
    pub(super) fn for_template(
        &self,
        lists_none: impl FnOnce() -> bool,
    ) -> Cow<'_, Map<String, Value>> {
        if !self.none_asked || !lists_none() {
            return Cow::Borrowed(&self.kwargs);
        }
        let mut kwargs = self.kwargs.clone();
        kwargs.insert("reasoning_effort".to_owned(), Value::from(NONE));
        Cow::Owned(kwargs)
    }
}

/// The effort that also turns thinking off.
pub(super) const NONE: &str = "none";

/// The levels llama-server tries on a template, lowest first
/// (`common/jinja/caps.cpp:596` at `b12774`).
const CANDIDATES: [&str; 7] = [NONE, "minimal", "low", "medium", "high", "xhigh", "max"];

/// A level no template knows, whose render is the template's fallback
/// (`common/jinja/caps.cpp:628` at `b12774`).
const UNKNOWN: &str = "REASONING_EFFORT_UNKNOWN";

/// The effort levels a template honours, from what it `renders` for each:
/// llama-server's `reasoning_effort_levels`, worked out as it works them out
/// (`common/jinja/caps.cpp:596-655` at `b12774`).
///
/// `renders` is the template's prompt for one fixed chat at an effort, or
/// `None` when the template raises on it. A level that raises is out, and so
/// is one that renders as an unknown level does, which the template does not
/// honour. Levels sharing a render are one level, kept under the highest
/// name, so a lower name is listed only while no later one renders as it
/// does.
///
/// llama-server works the list out only for a template its probe saw read
/// the effort (`common/jinja/caps.cpp:589-593` at `b12774`). That gate is not
/// asked here. When `renders` differs between two efforts only by the effort,
/// as [`ChatTemplate::reasoning_effort_levels`](super::ChatTemplate::reasoning_effort_levels)
/// renders, a template that never reads the effort renders every level as it
/// renders the unknown one, and its list is empty either way.
pub(super) fn effort_levels(renders: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let unknown = renders(UNKNOWN);
    let mut seen: Vec<String> = Vec::new();
    let mut levels: Vec<String> = Vec::new();
    for level in CANDIDATES {
        let Some(rendered) = renders(level) else {
            continue;
        };
        if unknown.as_ref() == Some(&rendered) {
            continue;
        }
        if let Some(at) = seen.iter().position(|earlier| *earlier == rendered) {
            level.clone_into(&mut levels[at]);
        } else {
            seen.push(rendered);
            levels.push(level.to_owned());
        }
    }
    levels
}

/// The `reasoning_effort` variables of `effort`, as the probe and a render
/// both set them (`caps_apply_reasoning_effort`, `common/jinja/caps.cpp:31-35`
/// at `b12774`).
pub(super) fn effort_variables(effort: &str) -> [(String, JinjaValue); 2] {
    ["reasoning_effort", "reasoning_strength"]
        .map(|name| (name.to_owned(), JinjaValue::from(effort)))
}

/// The variables a `preserve_reasoning` boolean and a `reasoning_effort`
/// string set before the kwargs are laid over them
/// (`common/jinja/caps.cpp:24-35`, `common/chat.cpp:912-919`).
pub(super) fn reasoning_variables(kwargs: &Map<String, Value>) -> BTreeMap<String, JinjaValue> {
    let mut set = BTreeMap::new();
    if let Some(on) = kwargs.get("preserve_reasoning").and_then(Value::as_bool) {
        set.insert("preserve_thinking".to_owned(), JinjaValue::from(on));
        for off in [
            "clear_thinking",
            "truncate_history_thinking",
            "drop_thinking",
        ] {
            set.insert(off.to_owned(), JinjaValue::from(!on));
        }
    }
    if let Some(effort) = kwargs.get("reasoning_effort").and_then(Value::as_str)
        && !effort.is_empty()
    {
        set.extend(effort_variables(effort));
    }
    set
}
