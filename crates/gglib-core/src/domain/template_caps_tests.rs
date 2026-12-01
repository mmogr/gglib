//! Tests for [`super::TemplateCaps`] and friends.

use super::*;

/// The eleven wire keys, byte-for-byte as the measurements transcribed them,
/// sorted: nine bools from `b1-10bf611`, `reasoning_effort_levels` from
/// `b11960`, which added it (llama.cpp#31271), and `reasoning_effort_rejected`
/// from `b12774`, which added it (llama.cpp#32332). Transcribed from the wire,
/// not from the C++ source — the report is the contract, per ADR 0007's
/// method.
const MEASURED_KEYS: [&str; 11] = [
    "reasoning_effort_levels",
    "reasoning_effort_rejected",
    "supports_object_arguments",
    "supports_parallel_tool_calls",
    "supports_preserve_reasoning",
    "supports_reasoning_effort",
    "supports_string_content",
    "supports_system_role",
    "supports_tool_calls",
    "supports_tools",
    "supports_typed_content",
];

/// Shaped like config A (gpt-oss template) of the 2026-08-17 measurement:
/// the key set and the explicit-`false` serialization are transcribed from
/// the wire — that build always wrote all nine bools, `false`s included —
/// and `supports_reasoning_effort: true` is A's measured value. The other
/// bools are representative; the pin below is about the *keys*.
/// `reasoning_effort_levels` and `reasoning_effort_rejected` were added here
/// by hand from the `b11960` and `b12774` bodies
/// (`contracts/upstream/llama/bodies/props.*.json`, all `[]`); their values
/// beside `supports_reasoning_effort: true` are placeholders, not a reading
/// of config A.
const MEASURED_CONFIG_A: &str = r#"{
    "reasoning_effort_levels": [],
    "reasoning_effort_rejected": [],
    "supports_tools": true,
    "supports_tool_calls": true,
    "supports_system_role": true,
    "supports_parallel_tool_calls": true,
    "supports_preserve_reasoning": true,
    "supports_reasoning_effort": true,
    "supports_string_content": true,
    "supports_typed_content": false,
    "supports_object_arguments": false
}"#;

/// **The pin.** Serializing a fully-populated `TemplateCaps` must yield
/// exactly the measured key set: an upstream rename or addition that this
/// struct has not caught up with fails here, loudly, rather than reading
/// forever as "absent".
#[test]
fn the_struct_names_exactly_the_measured_keys() {
    let full: TemplateCaps =
        serde_json::from_str(MEASURED_CONFIG_A).expect("measured fixture parses");
    let value = serde_json::to_value(&full).expect("serializes");
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("an object")
        .iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, _)| k.as_str())
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys, MEASURED_KEYS,
        "wire keys drifted from the measurement"
    );
}

#[test]
fn the_measured_report_parses_with_every_field_present() {
    let caps: TemplateCaps = serde_json::from_str(MEASURED_CONFIG_A).unwrap();
    assert_eq!(caps.supports_reasoning_effort, Some(true));
    assert_eq!(
        caps.supports_typed_content,
        Some(false),
        "an explicit false must survive as Some(false), not collapse to None"
    );
    assert_eq!(caps.reasoning_effort_levels, Some(Vec::new()));
    assert_eq!(caps.reasoning_effort_rejected, Some(Vec::new()));
    let value = serde_json::to_value(&caps).unwrap();
    assert!(
        value.as_object().unwrap().values().all(|v| !v.is_null()),
        "all eleven fields were on the wire, so all eleven must be Some"
    );
}

/// Five caps default `true` upstream, so a key the server did not report
/// licenses no conclusion — it must parse as `None`, never as `false`.
#[test]
fn an_absent_key_stays_none_rather_than_defaulting_to_false() {
    let caps: TemplateCaps = serde_json::from_str(r#"{"supports_tools": false}"#).unwrap();
    assert_eq!(caps.supports_tools, Some(false));
    assert_eq!(caps.supports_reasoning_effort, None);
    assert_eq!(caps.supports_system_role, None);
}

/// A future build adding a twelfth cap must not make the eleven known ones
/// unreadable.
#[test]
fn an_unknown_key_is_ignored_rather_than_failing_the_parse() {
    let caps: TemplateCaps = serde_json::from_str(
        r#"{"supports_reasoning_effort": true, "supports_time_travel": true}"#,
    )
    .unwrap();
    assert_eq!(caps.supports_reasoning_effort, Some(true));
}

// ── The support answer ────────────────────────────────────────────────────

#[test]
fn an_observed_true_answers_yes() {
    let caps: TemplateCaps = serde_json::from_str(MEASURED_CONFIG_A).unwrap();
    assert_eq!(reasoning_effort_support(&Some(caps)), Support::Yes);
}

#[test]
fn an_observed_false_answers_no() {
    let caps = TemplateCaps {
        supports_reasoning_effort: Some(false),
        ..TemplateCaps::default()
    };
    assert_eq!(reasoning_effort_support(&Some(caps)), Support::No);
}

/// Unknown never gates, stated twice: no caps at all, and caps that did not
/// carry the field, both answer `Unknown` — never `No`.
#[test]
fn never_observed_and_field_absent_both_answer_unknown() {
    assert_eq!(reasoning_effort_support(&None), Support::Unknown);
    assert_eq!(
        reasoning_effort_support(&Some(TemplateCaps::default())),
        Support::Unknown
    );
}

/// The preserve-reasoning answer reads its own field, with the same three arms.
#[test]
fn preserve_reasoning_reads_its_own_field() {
    let caps = |v| TemplateCaps {
        supports_preserve_reasoning: v,
        supports_reasoning_effort: Some(true),
        ..TemplateCaps::default()
    };
    assert_eq!(
        preserve_reasoning_support(&Some(caps(Some(true)))),
        Support::Yes
    );
    assert_eq!(
        preserve_reasoning_support(&Some(caps(Some(false)))),
        Support::No
    );
    assert_eq!(
        preserve_reasoning_support(&Some(caps(None))),
        Support::Unknown
    );
    assert_eq!(preserve_reasoning_support(&None), Support::Unknown);
}

// ── The tri-state ─────────────────────────────────────────────────────────

#[test]
fn the_default_state_is_not_yet_read() {
    assert_eq!(TemplateCapsState::default(), TemplateCapsState::NotYetRead);
}

#[test]
fn only_a_read_state_yields_caps() {
    let caps: TemplateCaps = serde_json::from_str(MEASURED_CONFIG_A).unwrap();
    assert!(TemplateCapsState::NotYetRead.caps().is_none());
    assert!(
        TemplateCapsState::Unreadable { reason: "x".into() }
            .caps()
            .is_none()
    );
    assert_eq!(
        TemplateCapsState::Read { caps: caps.clone() }.caps(),
        Some(&caps)
    );
}

/// A row stored by a build before `b12774` holds ten keys. It reads, and the
/// key it lacks is unknown, not an empty list.
#[test]
fn a_row_stored_without_the_rejected_list_reads_it_as_unknown() {
    let stored = MEASURED_CONFIG_A.replace("\"reasoning_effort_rejected\": [],", "");
    assert!(!stored.contains("reasoning_effort_rejected"));
    let caps: TemplateCaps = serde_json::from_str(&stored).expect("a ten-key row reads");
    assert_eq!(caps.reasoning_effort_rejected, None);
    assert_eq!(caps.reasoning_effort_levels, Some(Vec::new()));
    assert_eq!(caps.supports_reasoning_effort, Some(true));
}

/// Caps with the two effort lists as `/props` reports them.
fn effort_lists(levels: &[&str], rejected: Option<&[&str]>) -> TemplateCaps {
    let words = |list: &[&str]| list.iter().map(|&w| w.to_owned()).collect();
    TemplateCaps {
        supports_reasoning_effort: Some(true),
        reasoning_effort_levels: Some(words(levels)),
        reasoning_effort_rejected: rejected.map(words),
        ..TemplateCaps::default()
    }
}

/// gpt-oss-20b's list at `b12774` starts with `none`, which is no level of
/// gglib's, so the levels read leave it out.
#[test]
fn a_listed_none_is_left_out_of_the_levels() {
    use ReasoningEffort::{High, Low, Max, Medium, Minimal, XHigh};
    let caps = effort_lists(
        &["none", "minimal", "low", "medium", "high", "xhigh", "max"],
        Some(&[]),
    );

    assert_eq!(
        reasoning_effort_levels(&Some(caps)),
        Some(vec![Minimal, Low, Medium, High, XHigh, Max])
    );
}

/// Qwen3.8 27B's template rejects `minimal` and `max`: the rejected list reads
/// as those two, in its order.
#[test]
fn the_rejected_levels_read_as_gglibs_levels() {
    let caps = effort_lists(&["low", "medium", "xhigh"], Some(&["minimal", "max"]));

    assert_eq!(
        reasoning_effort_rejected(&Some(caps)),
        Some(vec![ReasoningEffort::Minimal, ReasoningEffort::Max])
    );
    assert_eq!(
        reasoning_effort_rejected(&Some(effort_lists(&[], Some(&[])))),
        Some(Vec::new())
    );
}

/// No caps, or caps without the key, are unknown, and a word that is no level
/// is left out.
#[test]
fn an_unrecorded_rejected_list_is_unknown() {
    assert_eq!(reasoning_effort_rejected(&None), None);
    assert_eq!(
        reasoning_effort_rejected(&Some(effort_lists(&["low"], None))),
        None
    );
    assert_eq!(
        reasoning_effort_rejected(&Some(effort_lists(&["low"], Some(&["banana", "max"])))),
        Some(vec![ReasoningEffort::Max])
    );
}

/// The caps round-trip through the JSON the model row stores.
#[test]
fn caps_round_trip_through_serde() {
    let caps: TemplateCaps = serde_json::from_str(MEASURED_CONFIG_A).unwrap();
    let json = serde_json::to_string(&caps).unwrap();
    let back: TemplateCaps = serde_json::from_str(&json).unwrap();
    assert_eq!(caps, back);
}
