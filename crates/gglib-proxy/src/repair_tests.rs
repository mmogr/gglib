//! Tests for [`super`]: whether a turn is re-issued, and which response wins.
//!
//! Moved out of `repair.rs` as they were. The accumulator and event synthesis
//! tests are in `repair_stream_tests.rs`, a child of this module that shares
//! its fixtures.

use super::*;
use serde_json::json;

fn request(tool_choice: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "model": "m",
        "messages": [{"role": "user", "content": "read it"}],
        "tool_choice": tool_choice,
        "tools": [{
            "type": "function",
            "function": {
                "name": "read_file",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "max_lines": {"type": "integer"}
                    },
                    "required": ["path"]
                }
            }
        }]
    }))
    .unwrap()
}

fn response(arguments: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "choices": [{
            "message": {
                "role": "assistant",
                "tool_calls": [{
                    "type": "function",
                    "function": {"name": "read_file", "arguments": arguments}
                }]
            }
        }]
    }))
    .unwrap()
}

/// What a re-issue says of its violations is what the log prints, so it
/// does not hold the name of a tool nobody offered, which is the model's own
/// word. (A property nobody declared is held out by `Violation::logged`, and
/// tested with it.)
#[test]
fn a_reissues_violations_hold_no_word_the_model_chose() {
    let called = serde_json::to_vec(&json!({
        "choices": [{
            "message": {
                "role": "assistant",
                "tool_calls": [{
                    "type": "function",
                    "function": {"name": "NAME-SECRET", "arguments": "{}"}
                }]
            }
        }]
    }))
    .unwrap();

    let d = decide(&request(&json!("auto")), &called, true);

    let Decision::Reissue { violations, .. } = d else {
        panic!("expected a re-issue, got {d:?}");
    };
    assert!(!violations.is_empty());
    let said = violations.join("; ");
    assert!(!said.contains("SECRET"), "{said}");
}

/// The measured Llama 3.2 failure: an integer field carrying a string.
#[test]
fn a_schema_violation_on_the_auto_path_is_reissued() {
    let d = decide(
        &request(&json!("auto")),
        &response(r#"{"path":"a","max_lines":"42"}"#),
        true,
    );

    let Decision::Reissue { body, violations } = d else {
        panic!("expected a re-issue, got {d:?}");
    };
    assert!(violations[0].contains("max_lines"), "{violations:?}");

    let parsed: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["tool_choice"], "required");
    assert_eq!(
        parsed["messages"],
        request_value()["messages"],
        "prefix unchanged"
    );
}

fn request_value() -> Value {
    serde_json::from_slice(&request(&json!("auto"))).unwrap()
}

/// The repair must go out non-streaming, or a second SSE pipeline would
/// have to run inside the first.
#[test]
fn the_repair_request_is_non_streaming() {
    let Decision::Reissue { body, .. } = decide(
        &request(&json!("auto")),
        &response(r#"{"path":"a","max_lines":"42"}"#),
        true,
    ) else {
        panic!("expected a re-issue");
    };

    let parsed: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["stream"], false);
    assert!(parsed.get("stream_options").is_none());
}

#[test]
fn a_conformant_call_is_forwarded() {
    assert_eq!(
        decide(&request(&json!("auto")), &response(r#"{"path":"a"}"#), true),
        Decision::Forward(Skipped::Conformant)
    );
}

/// Re-issuing with `required` when the client already asked for it would
/// reproduce the same failure at full cost.
#[test]
fn an_already_required_request_is_not_reissued() {
    assert_eq!(
        decide(
            &request(&json!("required")),
            &response(r#"{"path":"a","max_lines":"42"}"#),
            true
        ),
        Decision::Forward(Skipped::AlreadyConstrained)
    );
}

/// Absent `tool_choice` is `auto` per the `OpenAI` contract, and is what
/// most clients actually send.
#[test]
fn an_absent_tool_choice_counts_as_auto() {
    let d = decide(
        &request(&json!(null)),
        &response(r#"{"path":"a","max_lines":"42"}"#),
        true,
    );
    assert!(matches!(d, Decision::Reissue { .. }));
}

#[test]
fn disabling_repair_forwards_everything() {
    assert_eq!(
        decide(
            &request(&json!("auto")),
            &response(r#"{"path":"a","max_lines":"42"}"#),
            false
        ),
        Decision::Forward(Skipped::Disabled)
    );
}

#[test]
fn an_unreadable_body_is_forwarded() {
    assert_eq!(
        decide(b"not json", &response(r#"{"path":"a"}"#), true),
        Decision::Forward(Skipped::Unreadable)
    );
}

#[test]
fn a_response_without_tool_calls_is_not_applicable() {
    let plain = serde_json::to_vec(&json!({
        "choices": [{"message": {"role": "assistant", "content": "hello"}}]
    }))
    .unwrap();

    assert_eq!(
        decide(&request(&json!("auto")), &plain, true),
        Decision::Forward(Skipped::NotApplicable)
    );
}

#[test]
fn a_conformant_repair_replaces_the_original() {
    let original = Bytes::from(response(r#"{"path":"a","max_lines":"42"}"#));
    let repaired = Bytes::from(response(r#"{"path":"a","max_lines":42}"#));

    let (chosen, did_repair) = choose(&request(&json!("auto")), original, repaired.clone());

    assert!(did_repair);
    assert_eq!(chosen, repaired);
}

/// Fail-open: a repair that is still wrong must never be forwarded in
/// place of the original.
#[test]
fn a_still_invalid_repair_is_discarded() {
    let original = Bytes::from(response(r#"{"path":"a","max_lines":"42"}"#));
    let repaired = Bytes::from(response(r#"{"path":"a","max_lines":"still bad"}"#));

    let (chosen, did_repair) = choose(&request(&json!("auto")), original.clone(), repaired);

    assert!(!did_repair);
    assert_eq!(chosen, original);
}

#[test]
fn an_unreadable_repair_is_discarded() {
    let original = Bytes::from(response(r#"{"path":"a"}"#));
    let (chosen, did_repair) = choose(
        &request(&json!("auto")),
        original.clone(),
        Bytes::from_static(b"garbage"),
    );

    assert!(!did_repair);
    assert_eq!(chosen, original);
}

#[path = "repair_stream_tests.rs"]
mod repair_stream_tests;
