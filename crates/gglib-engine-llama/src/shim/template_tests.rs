//! The prompt a chat is decoded from is the one the pinned llama-server
//! renders for it, over the wire.

use serde_json::{Value, json};

use super::test_support::{json_of, running};
use crate::decoder::Script;

/// Qwen3-0.6B's template at the pin, as gglib-gguf's parity test holds it.
const QWEN3: &str = include_str!("../../../gglib-gguf/src/render/testdata/Qwen-Qwen3-0.6B.jinja");

/// What the pinned llama-server rendered for the recorder's fixed chat with
/// thinking on.
const THINKING: &str = include_str!(
    "../../../../contracts/upstream/llama/bodies/apply-template.Qwen-Qwen3-0.6B.thinking.txt"
);

/// The recorder's fixed chat, thinking on.
fn fixed_chat() -> Value {
    json!({
        "messages": [
            {"role": "system", "content": "You answer in one short sentence."},
            {"role": "user", "content": "What is the capital of France?"},
            {"role": "assistant", "content": "The capital of France is Paris."},
            {"role": "user", "content": "And of Italy?"},
        ],
        "chat_template_kwargs": {"enable_thinking": true},
    })
}

#[tokio::test]
async fn apply_template_and_the_decoded_prompt_are_the_pins_render() {
    let mut script = Script::new(["Rome."]);
    script.chat_template = QWEN3.to_owned();
    let shim = running(script).await;

    let (status, body) = shim.post("/apply-template", &fixed_chat()).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(json_of(&body)["prompt"], json!(THINKING));

    shim.post("/v1/chat/completions", &fixed_chat()).await;
    // The vocabulary adds its BOS when the prompt is tokenized.
    assert_eq!(shim.record().prompts, vec![format!("<s>{THINKING}")]);

    let props = json_of(&shim.get("/props").await.1);
    assert_eq!(props["chat_template"], json!(QWEN3));
    assert_eq!(props["bos_token"], json!("<s>"));
}

/// Inkling-2-Mini's template as gglib-gguf's effort tests hold it: it lists
/// `none`, and reads the effort and never `enable_thinking`.
const INKLING_2: &str =
    include_str!("../../../gglib-gguf/src/render/testdata/thinkingmachines-Inkling-2-Mini.jinja");

/// What the pinned llama-server rendered for Qwen3-0.6B's fixed chat with
/// thinking off.
const NO_THINKING: &str = include_str!(
    "../../../../contracts/upstream/llama/bodies/apply-template.Qwen-Qwen3-0.6B.no-thinking.txt"
);

/// A request's `reasoning_effort: "none"` reaches a template that lists
/// `none`, as the pinned llama-server hands it on: the prompts are what it
/// rendered for this question under Inkling 2's template, with nothing about
/// thinking, and with `"none"` beside a budget of 0 and `enable_thinking:
/// false`.
#[tokio::test]
async fn none_reaches_a_template_that_lists_it() {
    let mut script = Script::new(["391."]);
    script.chat_template = INKLING_2.to_owned();
    let shim = running(script).await;
    let question = json!({"messages": [{"role": "user", "content": "What is 17 times 23?"}]});
    let prompt = "<|message_system|><|content_text|>Thinking effort level: 0.9<|end_message|>\
                  <|message_user|><|content_text|>What is 17 times 23?<|end_message|>";

    let (status, body) = shim.post("/apply-template", &question).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(json_of(&body)["prompt"], json!(prompt));

    let mut none = question.clone();
    none["reasoning_budget_tokens"] = json!(0);
    none["chat_template_kwargs"] = json!({"enable_thinking": false});
    none["reasoning_effort"] = json!("none");
    let off = prompt.replace("level: 0.9", "level: 0");
    let (status, body) = shim.post("/apply-template", &none).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(json_of(&body)["prompt"], json!(off));

    shim.post("/v1/chat/completions", &none).await;
    assert_eq!(shim.record().prompts, vec![format!("<s>{off}")]);
}

/// On a template that does not list `none` it only turns thinking off.
#[tokio::test]
async fn none_only_turns_thinking_off_on_a_template_that_does_not_list_it() {
    let mut script = Script::new(["Rome."]);
    script.chat_template = QWEN3.to_owned();
    let shim = running(script).await;
    let mut none = fixed_chat();
    none["chat_template_kwargs"] = json!({});
    none["reasoning_effort"] = json!("none");

    let (status, body) = shim.post("/apply-template", &none).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(json_of(&body)["prompt"], json!(NO_THINKING));
}
