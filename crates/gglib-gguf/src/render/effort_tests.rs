//! A template's effort levels, and the `"none"` a request asks for, held to
//! what the pinned llama-server works out and renders.
//!
//! The Inkling 2 readings are what llama-server `b12774` answered on
//! stories260K with `testdata/thinkingmachines-Inkling-2-Mini.jinja` given
//! as a file: `GET /props` for the levels, and `POST /apply-template` for
//! one user turn asked three ways. It answered the same for the template as
//! the model carries it, with its `generation` tag.

use serde_json::{Value, json};

use super::kwargs::effort_levels;
use super::{ChatKwargs, ChatMessage, ChatTemplate, VocabTokens, render_chat};

/// Inkling-2-Mini's template, which reads the effort and never
/// `enable_thinking`, less the one `generation` tag minijinja does not know.
const INKLING_2: &str = include_str!("testdata/thinkingmachines-Inkling-2-Mini.jinja");

/// The pin's `chat_template_caps.reasoning_effort_levels` for it: `xhigh`
/// renders as `max` does, and is kept under that name.
const INKLING_2_LEVELS: [&str; 6] = ["none", "minimal", "low", "medium", "high", "max"];

/// The pin's prompt for the question with nothing about thinking, and with
/// thinking off as the request pipeline sends it.
const INKLING_2_THINKING: &str = "<|message_system|><|content_text|>Thinking effort level: 0.9<|end_message|><|message_user|><|content_text|>What is 17 times 23?<|end_message|>";

/// The pin's prompt for the question with `reasoning_effort: "none"`.
const INKLING_2_NONE: &str = "<|message_system|><|content_text|>Thinking effort level: 0<|end_message|><|message_user|><|content_text|>What is 17 times 23?<|end_message|>";

/// Takes `none` and `low`, and raises on any other effort it is given.
const LISTS_NONE: &str = "{% if reasoning_effort is defined and reasoning_effort not in ('none', 'low') %}{{ raise_exception('unknown effort') }}{% endif %}effort={{ reasoning_effort | default('unset') }};thinking={{ enable_thinking }}";

/// Takes `low` and `high`, and raises on any other effort, `none` among them.
const RAISES_ON_NONE: &str = "{% if reasoning_effort is defined and reasoning_effort not in ('low', 'high') %}{{ raise_exception('unknown effort') }}{% endif %}effort={{ reasoning_effort | default('unset') }}";

/// Writes `little` for `none` and for `minimal`, and `much` for anything else.
const NONE_IS_MINIMAL: &str =
    "{% if reasoning_effort in ('none', 'minimal') %}little{% else %}much{% endif %}";

/// Never reads the effort.
const IGNORES_EFFORT: &str = "thinking={{ enable_thinking }}";

/// stories260K's tokens, as the pin served them beside the readings.
fn template(source: &str) -> ChatTemplate {
    let vocab = VocabTokens {
        bos: "<s>".to_owned(),
        eos: "</s>".to_owned(),
        add_bos: true,
        add_eos: false,
    };
    ChatTemplate::new(source, vocab).expect("compiles")
}

fn levels(source: &str) -> Vec<String> {
    template(source).reasoning_effort_levels().to_vec()
}

/// `source` over the question, with `asked` laid over the request.
fn prompt(source: &str, asked: &Value) -> String {
    let kwargs = ChatKwargs::from_request(asked).expect("valid");
    let user = [ChatMessage::new("user", "What is 17 times 23?")];
    render_chat(&template(source), &user, true, &kwargs).expect("renders")
}

#[test]
fn a_level_that_raises_or_renders_as_an_unknown_one_is_no_level() {
    assert_eq!(levels(LISTS_NONE), ["none", "low"]);
    assert_eq!(levels(RAISES_ON_NONE), ["low", "high"]);
    assert_eq!(levels(IGNORES_EFFORT), [] as [&str; 0]);
}

/// The unknown level renders `much`, so only the levels that render `little`
/// are honoured, and the two of them are one level under the higher name.
#[test]
fn levels_that_render_alike_are_one_level_under_the_highest_name() {
    assert_eq!(levels(NONE_IS_MINIMAL), ["minimal"]);
}

/// The rule itself, on renders written out: `low` renders as `none` does
/// and takes its place, ahead of `minimal`; `medium` raises; `high` and
/// `xhigh` share a render; and `max` renders as the unknown level does.
#[test]
fn the_list_keeps_first_seen_order_and_the_last_name_of_each_render() {
    let renders = |effort: &str| match effort {
        "none" | "low" => Some("a"),
        "minimal" => Some("b"),
        "medium" => None,
        "high" | "xhigh" => Some("c"),
        _ => Some("d"),
    };
    let listed = effort_levels(|effort| renders(effort).map(str::to_owned));
    assert_eq!(listed, ["low", "minimal", "xhigh"]);
    // Nothing is a level of a template that raises on every level but the unknown one.
    let raises = |effort: &str| (effort == "REASONING_EFFORT_UNKNOWN").then(String::new);
    assert_eq!(effort_levels(raises), [] as [&str; 0]);
    // With the unknown level raising too, a level that renders is one.
    let only_low = |effort: &str| (effort == "low").then(String::new);
    assert_eq!(effort_levels(only_low), ["low"]);
}

/// The probe is llama-server's: one user turn `User message`, an empty list
/// of tools, empty `bos_token` and `eos_token`, the generation prompt asked
/// for and thinking on. Each template writes the effort only under one of
/// those, so it has levels only if the probe gives it that.
#[test]
fn the_probe_gives_a_template_what_llama_servers_gives_it() {
    let conditions = [
        "enable_thinking",
        "add_generation_prompt",
        "bos_token == '' and eos_token == ''",
        "tools is defined and tools | length == 0",
        "messages | length == 1 and messages[0].role == 'user' and messages[0].content == 'User message'",
    ];
    for condition in conditions {
        let source = format!("{{% if {condition} %}}{{{{ reasoning_effort }}}}{{% endif %}}");
        assert_eq!(
            levels(&source),
            ["none", "minimal", "low", "medium", "high", "xhigh", "max"],
            "{condition}"
        );
    }
}

/// Every render of the probe is of one moment, so a template that writes
/// the time and never reads the effort has no levels, as llama-server's
/// gate on a template that never reads it gives it none.
#[test]
fn a_template_that_writes_the_time_and_no_effort_has_no_levels() {
    assert_eq!(levels("{{ strftime_now('%f') }}"), [] as [&str; 0]);
}

#[test]
fn none_is_handed_to_a_template_that_lists_it_with_thinking_off() {
    let none = json!({"reasoning_effort": "none"});
    assert_eq!(prompt(LISTS_NONE, &none), "effort=none;thinking=False");
    assert_eq!(prompt(LISTS_NONE, &json!({})), "effort=unset;thinking=True");
    // Over a level the request's own kwargs name, as llama-server lays it.
    let both =
        json!({"reasoning_effort": "none", "chat_template_kwargs": {"reasoning_effort": "low"}});
    assert_eq!(prompt(LISTS_NONE, &both), "effort=none;thinking=False");
}

#[test]
fn none_is_handed_under_both_of_the_efforts_names() {
    let source = "{% if reasoning_strength in ('none', 'low') %}{{ reasoning_effort }}/{{ reasoning_strength }}{% else %}other{% endif %}";
    assert_eq!(levels(source), ["none", "low"]);
    assert_eq!(
        prompt(source, &json!({"reasoning_effort": "none"})),
        "none/none"
    );
}

/// A template that raises on `none` renders, and is not given it; nor is one
/// where `none` is only another name of `minimal`, nor one that ignores it.
#[test]
fn none_is_left_out_for_a_template_that_does_not_list_it() {
    let none = json!({"reasoning_effort": "none"});
    assert_eq!(prompt(RAISES_ON_NONE, &none), "effort=unset");
    let both =
        json!({"reasoning_effort": "none", "chat_template_kwargs": {"reasoning_effort": "low"}});
    assert_eq!(prompt(RAISES_ON_NONE, &both), "effort=unset");
    assert_eq!(prompt(NONE_IS_MINIMAL, &none), "much");
    assert_eq!(prompt(IGNORES_EFFORT, &none), "thinking=False");
}

/// A budget of 0 is not `"none"`: it turns thinking off and names no effort,
/// on a template that lists `none` too.
#[test]
fn a_budget_of_zero_alone_hands_no_effort_on() {
    let off = json!({"reasoning_budget_tokens": 0});
    assert_eq!(prompt(LISTS_NONE, &off), "effort=unset;thinking=False");
}

#[test]
fn inkling_2s_levels_are_the_pinned_llama_servers() {
    assert_eq!(levels(INKLING_2), INKLING_2_LEVELS);
}

#[test]
fn inkling_2_renders_none_as_the_pinned_llama_server_renders_it() {
    let off = json!({
        "reasoning_budget_tokens": 0,
        "chat_template_kwargs": {"enable_thinking": false},
    });
    let mut none = off.clone();
    none["reasoning_effort"] = json!("none");
    assert_eq!(prompt(INKLING_2, &json!({})), INKLING_2_THINKING);
    assert_eq!(prompt(INKLING_2, &off), INKLING_2_THINKING);
    assert_eq!(prompt(INKLING_2, &none), INKLING_2_NONE);
}

/// Not a reading: llama-server was not asked this one. The template never
/// reads `enable_thinking`, so `"none"` alone renders as it does beside the
/// budget of 0.
#[test]
fn inkling_2_renders_none_alone_as_it_renders_it_beside_a_budget_of_zero() {
    assert_eq!(
        prompt(INKLING_2, &json!({"reasoning_effort": "none"})),
        INKLING_2_NONE
    );
}
