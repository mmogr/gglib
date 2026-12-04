use super::*;

// =========================================================================
// ErrorResponse construction tests
// =========================================================================

#[test]
fn error_response_new_sets_type_and_message() {
    let err = ErrorResponse::new("something broke", "server_error");
    assert_eq!(err.error.message, "something broke");
    assert_eq!(err.error.r#type, "server_error");
    assert!(err.error.code.is_none());
}

#[test]
fn error_response_with_code_sets_all_fields() {
    let err = ErrorResponse::with_code("bad input", "invalid_request", "bad_param");
    assert_eq!(err.error.message, "bad input");
    assert_eq!(err.error.r#type, "invalid_request");
    assert_eq!(err.error.code.as_deref(), Some("bad_param"));
}

#[test]
fn error_response_model_loading_has_correct_code() {
    let err = ErrorResponse::model_loading();
    assert_eq!(err.error.code.as_deref(), Some("model_loading"));
    assert_eq!(err.error.r#type, "service_unavailable");
    assert!(err.error.message.contains("loading"));
}

#[test]
fn error_response_model_not_found_includes_name() {
    let err = ErrorResponse::model_not_found("llama-3-8b");
    assert!(err.error.message.contains("llama-3-8b"));
    assert_eq!(err.error.code.as_deref(), Some("model_not_found"));
    assert_eq!(err.error.r#type, "invalid_request_error");
}

/// The message has to carry enough for a user to diagnose either reading of
/// the suffix — a renamed profile or a model tag that was never in the
/// catalog — so it names both and lists what does exist.
#[test]
fn error_response_profile_not_found_names_both_readings() {
    let err = ErrorResponse::profile_not_found("qwen:codeing", "codeing", Some("coding, chat"));
    assert!(err.error.message.contains("qwen:codeing"));
    assert!(err.error.message.contains("codeing"));
    assert!(err.error.message.contains("coding, chat"));
    assert_eq!(err.error.code.as_deref(), Some("profile_not_found"));
    assert_eq!(err.error.r#type, "invalid_request_error");
}

/// With nothing configured, say so rather than printing an empty list.
#[test]
fn error_response_profile_not_found_handles_no_configured_profiles() {
    let err = ErrorResponse::profile_not_found("qwen:coding", "coding", None);
    assert!(
        err.error
            .message
            .contains("no inference profiles are configured"),
        "unexpected message: {}",
        err.error.message
    );
}

#[test]
fn error_response_upstream_error_includes_reason() {
    let err = ErrorResponse::upstream_error("connection refused");
    assert!(err.error.message.contains("connection refused"));
    assert_eq!(err.error.code.as_deref(), Some("upstream_error"));
    assert_eq!(err.error.r#type, "server_error");
}

// =========================================================================
// ErrorResponse serialization tests (OpenAI format compliance)
// =========================================================================

#[test]
fn error_response_serializes_to_openai_format() {
    let err = ErrorResponse::model_not_found("test-model");
    let json = serde_json::to_value(&err).unwrap();

    // OpenAI format: { "error": { "message": ..., "type": ..., "code": ... } }
    assert!(
        json.get("error").is_some(),
        "must have top-level 'error' key"
    );
    let inner = &json["error"];
    assert!(inner.get("message").is_some());
    assert!(inner.get("type").is_some());
    assert!(inner.get("code").is_some());
}

#[test]
fn error_response_without_code_omits_code_field() {
    let err = ErrorResponse::new("oops", "server_error");
    let json = serde_json::to_value(&err).unwrap();
    // code is None, so with skip_serializing_if it should be absent
    // Actually code is not skip_serializing_if on ErrorDetail, it's Option
    // Let's verify the value is null or absent
    let code = &json["error"]["code"];
    assert!(code.is_null(), "code should be null when None");
}

// =========================================================================
// ModelRuntimeError → ErrorResponse conversion tests
// =========================================================================

#[test]
fn from_model_not_found_error() {
    let err: ErrorResponse = ModelRuntimeError::ModelNotFound("qwen-7b".into()).into();
    assert!(err.error.message.contains("qwen-7b"));
    assert_eq!(err.error.code.as_deref(), Some("model_not_found"));
}

#[test]
fn from_model_loading_error() {
    let err: ErrorResponse = ModelRuntimeError::ModelLoading.into();
    assert_eq!(err.error.code.as_deref(), Some("model_loading"));
}

#[test]
fn from_spawn_failed_error() {
    let err: ErrorResponse = ModelRuntimeError::SpawnFailed("port already in use".into()).into();
    assert!(err.error.message.contains("port already in use"));
    assert_eq!(err.error.code.as_deref(), Some("upstream_error"));
}

#[test]
fn from_health_check_failed_error() {
    let err: ErrorResponse =
        ModelRuntimeError::HealthCheckFailed("timeout after 30s".into()).into();
    assert!(err.error.message.contains("timeout after 30s"));
    assert_eq!(err.error.code.as_deref(), Some("upstream_error"));
}

/// A failed load is its own sentence over HTTP, with nothing wrapped round
/// it, and a code of its own (#1959 C5).
#[test]
fn from_load_failed_error() {
    use gglib_core::domain::RuntimeKind;
    use gglib_core::ports::{LoadCause, LoadFailure};

    let failure = LoadFailure {
        model: "qwen".to_owned(),
        runtime: RuntimeKind::Llama,
        cause: LoadCause::NotReady {
            waited_secs: 120,
            said: Some("load_tensors: loading model tensors".to_owned()),
        },
        fitted_context: None,
    };
    let err: ErrorResponse = ModelRuntimeError::LoadFailed(Box::new(failure.clone())).into();
    // The endpoint cannot tell this machine's clients from another's, so it
    // gives the kind of failure, not what the engine printed.
    assert_eq!(err.error.message, failure.remote_sentence());
    assert!(
        !err.error.message.contains("load_tensors"),
        "{}",
        err.error.message
    );
    assert_eq!(err.error.code.as_deref(), Some("model_load_failed"));
    assert_eq!(err.error.r#type, "server_error");
}

/// A spawn or health failure that is not a typed load failure is said in
/// its own words, not as a connection that failed: none was tried.
#[test]
fn a_spawn_failure_is_not_said_to_be_a_failed_connection() {
    let err: ErrorResponse = ModelRuntimeError::SpawnFailed("no binary".into()).into();
    assert_eq!(err.error.message, "Failed to start model: no binary");
    assert_eq!(err.error.code.as_deref(), Some("upstream_error"));
}

/// A missing file is answered with the model's name. The file's path is the
/// serving machine's, and no part of it is in the answer.
#[test]
fn a_missing_file_is_named_by_its_model_and_not_its_path() {
    let err: ErrorResponse = ModelRuntimeError::ModelFileNotFound {
        model: "qwen".into(),
        path: "/Users/someone/models/missing.gguf".into(),
    }
    .into();
    assert_eq!(err.error.message, "a file of qwen is missing on the hub");
    for kept in ["/Users", "someone", "missing.gguf"] {
        assert!(!err.error.message.contains(kept), "{:?}", err.error.message);
    }
    assert_eq!(err.error.r#type, "invalid_request_error");
    assert_eq!(err.error.code.as_deref(), Some("model_file_not_found"));
}

#[test]
fn from_internal_error() {
    let err: ErrorResponse = ModelRuntimeError::Internal("db locked".into()).into();
    assert_eq!(err.error.message, "db locked");
    assert_eq!(err.error.r#type, "server_error");
    assert_eq!(err.error.code.as_deref(), Some("internal_error"));
}

/// A launch refused for an image model reaches the client with the code a
/// chat request for it gets.
#[test]
fn from_image_model_cannot_chat_error() {
    let refused = ModelRuntimeError::ImageModelCannotChat("flux".into());
    assert_eq!(refused.suggested_status_code(), 400);

    let err: ErrorResponse = refused.into();
    assert!(
        err.error.message.contains("'flux'"),
        "{}",
        err.error.message
    );
    assert_eq!(err.error.r#type, "invalid_request_error");
    assert_eq!(err.error.code.as_deref(), Some("image_model_cannot_chat"));
}

/// Wire-format contract: `AdmissionTimeout` and `ModelLoading` must share the same
/// `service_unavailable` type so clients treat both as retryable with identical
/// backoff behavior.
#[test]
fn admission_timeout_and_model_loading_share_service_unavailable_type() {
    let loading: ErrorResponse = ModelRuntimeError::ModelLoading.into();
    let queued_out: ErrorResponse =
        ModelRuntimeError::AdmissionTimeout("never reached the front".into()).into();

    // Both must be service_unavailable (HTTP 503, retryable)
    assert_eq!(loading.error.r#type, "service_unavailable");
    assert_eq!(queued_out.error.r#type, "service_unavailable");

    // But codes should differ so clients can distinguish the cause
    assert_eq!(loading.error.code.as_deref(), Some("model_loading"));
    assert_eq!(queued_out.error.code.as_deref(), Some("admission_timeout"));
}

// =========================================================================
// ChatCompletionRequest deserialization tests
// =========================================================================

#[test]
fn chat_request_minimal_deserializes() {
    let json = r#"{
        "model": "llama-3",
        "messages": [{"role": "user", "content": "hello"}]
    }"#;
    let req: ChatCompletionRequest = serde_json::from_str(json).unwrap();
    assert_eq!(req.model, "llama-3");
    assert!(!req.stream, "stream should default to false");
    assert_eq!(req.messages.len(), 1);
    assert!(req.temperature.is_none());
    assert!(req.tools.is_none());
}

#[test]
fn chat_request_with_streaming_flag() {
    let json = r#"{
        "model": "test",
        "messages": [],
        "stream": true
    }"#;
    let req: ChatCompletionRequest = serde_json::from_str(json).unwrap();
    assert!(req.stream);
}

#[test]
fn chat_request_with_all_optional_fields() {
    let json = r#"{
        "model": "llama-3",
        "messages": [{"role": "user", "content": "hi"}],
        "temperature": 0.7,
        "top_p": 0.9,
        "max_tokens": 512,
        "stream": false,
        "n": 1,
        "stop": ["END"],
        "num_ctx": 8192,
        "tools": [{
            "type": "function",
            "function": {
                "name": "get_weather",
                "description": "Get weather",
                "parameters": {"type": "object"}
            }
        }],
        "tool_choice": "auto"
    }"#;
    let req: ChatCompletionRequest = serde_json::from_str(json).unwrap();
    assert_eq!(req.temperature, Some(0.7));
    assert_eq!(req.top_p, Some(0.9));
    assert_eq!(req.max_tokens, Some(512));
    assert_eq!(req.n, Some(1));
    assert_eq!(req.stop.as_ref().unwrap().len(), 1);
    assert_eq!(req.num_ctx, Some(8192));
    assert_eq!(req.tools.as_ref().unwrap().len(), 1);
    assert_eq!(req.tools.as_ref().unwrap()[0].function.name, "get_weather");
}

#[test]
fn chat_request_with_tool_message() {
    let json = r#"{
        "model": "test",
        "messages": [
            {"role": "user", "content": "What's the weather?"},
            {"role": "assistant", "content": null, "tool_calls": [{
                "id": "call_123",
                "type": "function",
                "function": {"name": "get_weather", "arguments": "{\"city\":\"NYC\"}"}
            }]},
            {"role": "tool", "tool_call_id": "call_123", "content": "72°F sunny"}
        ]
    }"#;
    let req: ChatCompletionRequest = serde_json::from_str(json).unwrap();
    assert_eq!(req.messages.len(), 3);
    assert_eq!(req.messages[1].role, "assistant");
    assert!(req.messages[1].tool_calls.is_some());
    assert_eq!(req.messages[2].role, "tool");
    assert_eq!(req.messages[2].tool_call_id.as_deref(), Some("call_123"));
}

// =========================================================================
// ChatCompletionResponse serialization tests
// =========================================================================

#[test]
fn chat_response_serializes_correctly() {
    let resp = ChatCompletionResponse {
        id: "chatcmpl-123".into(),
        object: "chat.completion".into(),
        created: 1_700_000_000,
        model: "llama-3".into(),
        choices: vec![ChatChoice {
            index: 0,
            message: ChatMessage {
                role: "assistant".into(),
                content: Some("Hello!".into()),
                tool_calls: None,
                tool_call_id: None,
            },
            finish_reason: Some("stop".into()),
        }],
        usage: Some(Usage {
            prompt_tokens: 10,
            completion_tokens: 5,
            total_tokens: 15,
        }),
    };

    let json = serde_json::to_value(&resp).unwrap();
    assert_eq!(json["id"], "chatcmpl-123");
    assert_eq!(json["object"], "chat.completion");
    assert_eq!(json["choices"][0]["message"]["role"], "assistant");
    assert_eq!(json["choices"][0]["message"]["content"], "Hello!");
    assert_eq!(json["choices"][0]["finish_reason"], "stop");
    assert_eq!(json["usage"]["total_tokens"], 15);
}

#[test]
fn chat_response_omits_none_usage() {
    let resp = ChatCompletionResponse {
        id: "test".into(),
        object: "chat.completion".into(),
        created: 0,
        model: "test".into(),
        choices: vec![],
        usage: None,
    };

    let json = serde_json::to_value(&resp).unwrap();
    assert!(json.get("usage").is_none() || json["usage"].is_null());
}

// =========================================================================
// Streaming chunk serialization tests
// =========================================================================

#[test]
fn chat_chunk_serializes_with_delta() {
    let chunk = ChatCompletionChunk {
        id: "chatcmpl-123".into(),
        object: "chat.completion.chunk".into(),
        created: 1_700_000_000,
        model: "llama-3".into(),
        choices: vec![ChatChunkChoice {
            index: 0,
            delta: ChatDelta {
                role: Some("assistant".into()),
                content: Some("Hi".into()),
                tool_calls: None,
            },
            finish_reason: None,
        }],
    };

    let json = serde_json::to_value(&chunk).unwrap();
    assert_eq!(json["object"], "chat.completion.chunk");
    assert_eq!(json["choices"][0]["delta"]["content"], "Hi");
    // finish_reason should be null (not omitted) for streaming
    assert!(json["choices"][0].get("finish_reason").is_some());
}

#[test]
fn chat_chunk_with_tool_call_delta() {
    let chunk = ChatCompletionChunk {
        id: "test".into(),
        object: "chat.completion.chunk".into(),
        created: 0,
        model: "test".into(),
        choices: vec![ChatChunkChoice {
            index: 0,
            delta: ChatDelta {
                role: None,
                content: None,
                tool_calls: Some(vec![ToolCallDelta {
                    index: 0,
                    id: Some("call_abc".into()),
                    r#type: Some("function".into()),
                    function: Some(ToolCallFunctionDelta {
                        name: Some("get_weather".into()),
                        arguments: Some("{\"city\":".into()),
                    }),
                }]),
            },
            finish_reason: None,
        }],
    };

    let json = serde_json::to_value(&chunk).unwrap();
    let tc = &json["choices"][0]["delta"]["tool_calls"][0];
    assert_eq!(tc["id"], "call_abc");
    assert_eq!(tc["function"]["name"], "get_weather");
}

#[test]
fn chat_delta_omits_none_fields() {
    let delta = ChatDelta {
        role: None,
        content: None,
        tool_calls: None,
    };
    let json = serde_json::to_value(&delta).unwrap();
    // All fields have skip_serializing_if, so the JSON should be minimal
    assert!(json.get("role").is_none() || json["role"].is_null());
    assert!(json.get("content").is_none() || json["content"].is_null());
    assert!(json.get("tool_calls").is_none() || json["tool_calls"].is_null());
}

// =========================================================================
// ChatMessage serialization tests
// =========================================================================

#[test]
fn chat_message_omits_none_tool_fields() {
    let msg = ChatMessage {
        role: "user".into(),
        content: Some("hello".into()),
        tool_calls: None,
        tool_call_id: None,
    };
    let json = serde_json::to_value(&msg).unwrap();
    assert_eq!(json["role"], "user");
    assert_eq!(json["content"], "hello");
    // tool_calls and tool_call_id should be omitted
    assert!(
        json.get("tool_calls").is_none() || json["tool_calls"].is_null(),
        "tool_calls should be omitted when None"
    );
}

#[test]
fn chat_message_with_tool_calls_serializes() {
    let msg = ChatMessage {
        role: "assistant".into(),
        content: None,
        tool_calls: Some(vec![ToolCall {
            id: "call_1".into(),
            r#type: "function".into(),
            function: ToolCallFunction {
                name: "search".into(),
                arguments: r#"{"q":"rust"}"#.into(),
            },
        }]),
        tool_call_id: None,
    };
    let json = serde_json::to_value(&msg).unwrap();
    assert!(json.get("content").is_none() || json["content"].is_null());
    assert_eq!(json["tool_calls"][0]["id"], "call_1");
    assert_eq!(json["tool_calls"][0]["function"]["name"], "search");
}

// =========================================================================
// ChatRoutingEnvelope tests
// =========================================================================

#[test]
fn routing_envelope_extracts_model_stream_num_ctx() {
    let json = r#"{
        "model": "llama-3",
        "stream": true,
        "num_ctx": 16384,
        "messages": [{"role": "user", "content": "hello"}],
        "temperature": 0.7
    }"#;
    let env: ChatRoutingEnvelope = serde_json::from_str(json).unwrap();
    assert_eq!(env.model, "llama-3");
    assert!(env.stream);
    assert_eq!(env.num_ctx, Some(16384));
}

#[test]
fn routing_envelope_stream_defaults_false() {
    let json = r#"{"model": "test", "messages": []}"#;
    let env: ChatRoutingEnvelope = serde_json::from_str(json).unwrap();
    assert!(!env.stream);
    assert!(env.num_ctx.is_none());
}

/// Regression test for #438: content as an array of content parts must not
/// cause a 400 from the proxy. The routing envelope ignores `messages`
/// entirely, so any valid-JSON content form passes through.
#[test]
fn routing_envelope_accepts_array_form_content() {
    let json = r#"{
        "model": "gpt-4o",
        "messages": [
            {
                "role": "user",
                "content": [
                    {"type": "text", "text": "Hello"},
                    {"type": "image_url", "image_url": {"url": "https://example.com/img.png"}}
                ]
            }
        ]
    }"#;
    let env: ChatRoutingEnvelope = serde_json::from_str(json).unwrap();
    assert_eq!(env.model, "gpt-4o");
}

/// Regression test for #438: stop as a bare string (valid per `OpenAI` spec)
/// must not cause a 400.
#[test]
fn routing_envelope_accepts_stop_as_bare_string() {
    let json = r#"{"model": "test", "messages": [], "stop": "END"}"#;
    let env: ChatRoutingEnvelope = serde_json::from_str(json).unwrap();
    assert_eq!(env.model, "test");
}

#[test]
fn routing_envelope_rejects_missing_model() {
    let json = r#"{"messages": [], "stream": false}"#;
    let result: Result<ChatRoutingEnvelope, _> = serde_json::from_str(json);
    assert!(result.is_err(), "model is required");
}

// =========================================================================
// Pinned-mode error mapping
// =========================================================================

/// Carries its own code so a client can distinguish "no such model anywhere"
/// from "this endpoint serves exactly one model, and it isn't that one".
#[test]
fn pinned_model_mismatch_maps_to_its_own_code() {
    let err: ErrorResponse = ModelRuntimeError::PinnedModelMismatch {
        expected: "qwen2.5".to_string(),
        requested: "llama-3-8b".to_string(),
    }
    .into();

    assert_eq!(err.error.code.as_deref(), Some("pinned_model_mismatch"));
    assert_eq!(err.error.r#type, "invalid_request_error");
    assert!(err.error.message.contains("qwen2.5"), "{:?}", err.error);
    assert!(err.error.message.contains("llama-3-8b"), "{:?}", err.error);
}

/// Distinct from the plain not-found code, which is the whole reason for the
/// separate variant.
#[test]
fn pinned_model_mismatch_is_not_plain_model_not_found() {
    let pinned: ErrorResponse = ModelRuntimeError::PinnedModelMismatch {
        expected: "a".to_string(),
        requested: "b".to_string(),
    }
    .into();
    let plain = ErrorResponse::model_not_found("b");

    assert_ne!(pinned.error.code, plain.error.code);
}
