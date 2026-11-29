//! `OpenAI` request-body construction for [`LlmCompletionAdapter`].
//!
//! Pure translation from domain types to the OpenAI-compatible JSON wire
//! format, kept separate from the transport concerns in
//! [`super`] so the resulting body can be asserted on directly in tests
//! without an HTTP round trip.
//!
//! **Translation only.** Every transform that *reshapes* a request — the
//! reasoning strip, capability coalescing, resolving the sampling hierarchy —
//! belongs to [`gglib_core::request_pipeline`] and runs on the finished body in
//! [`LlmCompletionAdapter`]'s `chat_stream`, so the agent path and the proxy
//! apply the same ones in the same order. What this module writes is only what
//! the *caller* asked for.
//!
//! [`LlmCompletionAdapter`]: super::LlmCompletionAdapter

use serde_json::{Value, json};

use gglib_core::{
    domain::InferenceConfig,
    domain::agent::{AgentMessage, ToolCall, ToolDefinition},
};

use super::images::ImageUrls;

// =============================================================================
// Wire-format helpers
// =============================================================================

/// Map a domain [`AgentMessage`] to the `OpenAI` `messages` array element.
/// A user message's images are written from `images`, by id, and so is the
/// drawn picture the message at `index` carries, when it is the one that
/// does. A tool message is its text: the ids of its images are not sent.
fn message_to_openai(index: usize, msg: &AgentMessage, images: &ImageUrls) -> Value {
    match msg {
        AgentMessage::System { content } => {
            json!({ "role": "system", "content": content })
        }
        AgentMessage::User {
            content,
            images: ids,
        } => {
            json!({ "role": "user", "content": images.user_content(index, content, ids) })
        }
        AgentMessage::Assistant { content } => {
            // When tool_calls are present but text is None, omit the
            // "content" field entirely rather than sending `"content": null`.
            // Some LLM backends do not handle an explicit null well when
            // tool_calls is populated.  When there are no tool_calls and
            // text is None, we still send null to signal an empty reply.
            let has_tool_calls = !content.tool_calls.is_empty();
            let mut obj = if content.text.is_none() && has_tool_calls {
                json!({ "role": "assistant" })
            } else {
                json!({
                    "role": "assistant",
                    "content": content.text.as_deref().map_or(Value::Null, |s| Value::String(s.to_owned())),
                })
            };
            if has_tool_calls {
                let calls: Vec<Value> =
                    content.tool_calls.iter().map(tool_call_to_openai).collect();
                obj["tool_calls"] = Value::Array(calls);
            }
            // Where a client puts it, for stage 1 of the pipeline to keep or
            // strip as it does any client's.
            if let Some(reasoning) = &content.reasoning {
                obj["reasoning_content"] = Value::String(reasoning.clone());
            }
            obj
        }
        AgentMessage::Tool {
            tool_call_id,
            content,
            ..
        } => {
            json!({ "role": "tool", "tool_call_id": tool_call_id, "content": content })
        }
    }
}

/// Map a domain [`ToolCall`] to the `OpenAI` `tool_calls` array element.
///
/// The `OpenAI` API requires `arguments` to be a **JSON string**, not an object.
fn tool_call_to_openai(tc: &ToolCall) -> Value {
    json!({
        "id": tc.id,
        "type": "function",
        "function": {
            "name": tc.name,
            // arguments must be a JSON *string* per OpenAI spec
            "arguments": tc.arguments.to_string(),
        },
    })
}

/// Map a domain [`ToolDefinition`] to the `OpenAI` `tools` array element.
fn tool_def_to_openai(def: &ToolDefinition) -> Value {
    let parameters = def
        .input_schema
        .clone()
        .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));

    json!({
        "type": "function",
        "function": {
            "name": def.name,
            "description": def.description,
            "parameters": parameters,
        },
    })
}

// =============================================================================
// Body construction
// =============================================================================

/// Build the full `OpenAI` `/v1/chat/completions` request body.
///
/// Always emits `model`, `messages`, `stream`, `return_progress` and
/// `reasoning_control: true`.  `tools` /
/// `tool_choice` are added only when `tools` is non-empty, and sampling keys
/// only for the `Some` fields of `sampling`.
pub(super) fn build_chat_body(
    model: &str,
    messages: &[AgentMessage],
    tools: &[ToolDefinition],
    sampling: Option<&InferenceConfig>,
    images: &ImageUrls,
) -> Value {
    let openai_messages: Vec<Value> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| message_to_openai(index, message, images))
        .collect();
    let openai_tools: Vec<Value> = tools.iter().map(tool_def_to_openai).collect();

    let mut body = json!({
        "model": model,
        "messages": openai_messages,
        "stream": true,
        "return_progress": true,
        // Ask for the trailing usage chunk (the proxy path injects the same
        // override) so completion-token counts reach the stream collector —
        // the input to the benchmark speed axis.
        "stream_options": { "include_usage": true },
        // Lets a person end this reply's thinking while it streams
        // (`/v1/chat/completions/control`); a reply nobody presses is the
        // same reply without it.
        "reasoning_control": true,
    });
    if !openai_tools.is_empty() {
        body["tools"] = json!(openai_tools);
        body["tool_choice"] = json!("auto");
    }
    // Write the caller's own sampling parameters — the top layer of the
    // hierarchy, in the same place an external client would put them, so the
    // shared pipeline can read them back and resolve the rest beneath them.
    //
    // Applied through the same serde-driven helper the proxy uses, so the two
    // request paths cannot drift: a field added to InferenceConfig reaches
    // both. `to_openai_json_patch` emits only `Some` fields, already
    // snake_cased.
    if let Some(s) = sampling
        && let Some(obj) = body.as_object_mut()
    {
        for (k, v) in s.to_openai_json_patch() {
            obj.insert(k, v);
        }
    }

    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use gglib_core::domain::ReasoningEffort;

    /// Every value is exactly representable in both `f32` and `f64`, so the
    /// `f32 → f64` widening `serde_json` performs is lossless and the values
    /// can be compared against `json!` literals directly.
    fn full_config() -> InferenceConfig {
        InferenceConfig {
            temperature: Some(0.5),
            top_p: Some(0.75),
            top_k: Some(20),
            max_tokens: Some(512),
            repeat_penalty: Some(1.25),
            presence_penalty: Some(1.5),
            min_p: Some(0.0625),
            dry_multiplier: Some(0.75),
            dry_base: Some(1.75),
            dry_allowed_length: Some(2),
            dry_penalty_last_n: Some(-1),
            dynatemp_range: Some(0.5),
            dynatemp_exponent: Some(1.5),
            top_n_sigma: Some(1.0),
            frequency_penalty: Some(0.25),
            seed: Some(100),
            reasoning_effort: Some(ReasoningEffort::High),
            reasoning_budget_tokens: Some(4096),
        }
    }

    fn messages() -> Vec<AgentMessage> {
        vec![AgentMessage::User {
            content: "hello".to_string(),
            images: Vec::new(),
        }]
    }

    /// Every sampling key the proxy sends reaches this body too: both go
    /// through [`InferenceConfig::to_openai_json_patch`] ([#611]).
    ///
    /// [#611]: https://github.com/mmogr/gglib/issues/611
    #[test]
    fn sampling_emits_every_openai_key() {
        let config = full_config();
        let body = build_chat_body("m", &messages(), &[], Some(&config), &ImageUrls::default());

        assert_eq!(body["temperature"], json!(0.5));
        assert_eq!(body["top_p"], json!(0.75));
        assert_eq!(body["top_k"], json!(20));
        assert_eq!(body["max_tokens"], json!(512));
        assert_eq!(body["repeat_penalty"], json!(1.25));
        assert_eq!(body["presence_penalty"], json!(1.5));
        assert_eq!(body["min_p"], json!(0.0625));
        // The DRY set. `dry_penalty_last_n` is the one parameter here whose
        // meaningful value is negative (-1 = scan the whole context), so it
        // also guards against a future unsigned narrowing.
        assert_eq!(body["dry_multiplier"], json!(0.75));
        assert_eq!(body["dry_base"], json!(1.75));
        assert_eq!(body["dry_allowed_length"], json!(2));
        assert_eq!(body["dry_penalty_last_n"], json!(-1));
    }

    #[test]
    fn sampling_none_fields_are_omitted() {
        let config = InferenceConfig {
            temperature: Some(0.5),
            presence_penalty: Some(1.5),
            ..Default::default()
        };
        let body = build_chat_body("m", &messages(), &[], Some(&config), &ImageUrls::default());
        let obj = body.as_object().expect("body is an object");

        assert!(obj.contains_key("temperature"));
        assert!(obj.contains_key("presence_penalty"));
        for key in [
            "top_p",
            "top_k",
            "max_tokens",
            "repeat_penalty",
            "min_p",
            "dry_multiplier",
            "dry_base",
            "dry_allowed_length",
            "dry_penalty_last_n",
        ] {
            assert!(!obj.contains_key(key), "{key} should be absent, not null");
        }
        // Unset fields must be omitted entirely rather than sent as `null`.
        assert!(obj.values().all(|v| !v.is_null()));
    }

    #[test]
    fn sampling_absent_emits_no_sampling_keys() {
        let body = build_chat_body("m", &messages(), &[], None, &ImageUrls::default());
        let obj = body.as_object().expect("body is an object");

        for key in [
            "temperature",
            "top_p",
            "top_k",
            "max_tokens",
            "repeat_penalty",
            "presence_penalty",
            "min_p",
        ] {
            assert!(!obj.contains_key(key));
        }
    }

    #[test]
    fn sampling_does_not_clobber_transport_fields() {
        let config = full_config();
        let tools = vec![ToolDefinition::new("read_file")];
        let body = build_chat_body(
            "my-model",
            &messages(),
            &tools,
            Some(&config),
            &ImageUrls::default(),
        );

        assert_eq!(body["model"], json!("my-model"));
        assert_eq!(body["stream"], json!(true));
        assert_eq!(body["return_progress"], json!(true));
        assert_eq!(body["tool_choice"], json!("auto"));
        assert_eq!(body["tools"][0]["function"]["name"], json!("read_file"));
        assert_eq!(body["messages"][0]["content"], json!("hello"));
        // …and the sampling keys still landed alongside them.
        assert_eq!(body["min_p"], json!(0.0625));
    }

    /// Every turn arms llama-server's reasoning control, a JSON `true`: with
    /// tools and without, with a thinking budget and without.
    #[test]
    fn every_turn_arms_reasoning_control() {
        let tools = vec![ToolDefinition::new("read_file")];
        let budget = InferenceConfig {
            reasoning_budget_tokens: Some(256),
            ..Default::default()
        };
        let cases: [(&[ToolDefinition], Option<&InferenceConfig>); 4] = [
            (&[], None),
            (&tools, None),
            (&[], Some(&budget)),
            (&tools, Some(&budget)),
        ];
        for (tools, sampling) in cases {
            let body = build_chat_body("m", &messages(), tools, sampling, &ImageUrls::default());
            assert_eq!(body["reasoning_control"], json!(true), "{body}");
        }
    }

    /// An assistant message that holds its step's reasoning sends it as
    /// `reasoning_content`, beside its calls; one with none sends no key.
    #[test]
    fn an_assistant_messages_reasoning_is_sent_as_reasoning_content() {
        use gglib_core::domain::agent::AssistantContent;
        let step = |reasoning: Option<&str>| AgentMessage::Assistant {
            content: AssistantContent {
                text: None,
                tool_calls: vec![ToolCall {
                    id: "c1".to_owned(),
                    name: "read_file".to_owned(),
                    arguments: json!({}),
                }],
                reasoning: reasoning.map(str::to_owned),
            },
        };
        let messages = [step(Some("Read a.rs first.")), step(None)];

        let body = build_chat_body("m", &messages, &[], None, &ImageUrls::default());

        let kept = &body["messages"][0];
        assert_eq!(kept["reasoning_content"], json!("Read a.rs first."));
        assert_eq!(kept["tool_calls"][0]["id"], json!("c1"));
        assert!(kept.get("content").is_none(), "{kept}");
        let none = body["messages"][1].as_object().unwrap();
        assert!(!none.contains_key("reasoning_content"), "{none:?}");
    }
}
