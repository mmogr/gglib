//! A context asked to hold less than the decoder's batch. llama.cpp reads no
//! more a step than the size asked for, and rounds the context up past it, so
//! a prompt that fits the context can be longer than a step.

use std::path::Path;
use std::sync::Arc;

use gglib_core::ports::{LaunchOverrides, ModelRuntimePort as _};
use serde_json::{Value, json};

use super::llama_batch_tests::{REPLY, tokens};
use super::llama_tests::{GEMMA, STORIES, f16, greedy, loaded, model, pieces, progress, turn};
use super::{DEFAULT_GPU_LAYERS, LlamaDecoder, N_BATCH};
use crate::decoder::{Abort, Decoder as _};
use crate::runtime::InProcessRuntime;
use crate::runtime::test_support::{self, Catalog};
use crate::sys::{self, Context, DecodeStop, Model};

#[test]
fn a_context_says_how_many_tokens_it_reads_a_step_and_takes_no_more() {
    let Some(path) = model(STORIES) else { return };
    let _turn = turn();
    let _backend = sys::Backend::acquire();
    let model =
        Arc::new(Model::load(&path, DEFAULT_GPU_LAYERS, &Abort::new(), &mut |_| {}).unwrap());

    for (n_ctx, n_batch) in [(256, 256), (2048, N_BATCH)] {
        let model = Arc::clone(&model);
        let mut ctx = Context::new(model, n_ctx, N_BATCH, None, "f16", "f16").unwrap();
        assert_eq!(ctx.n_batch(), n_batch);

        let overfull = ctx.decode(&tokens(n_batch as usize + 1));

        let Err(DecodeStop::Failed(why)) = overfull else {
            panic!("{overfull:?}");
        };
        let n = n_batch + 1;
        assert_eq!(
            why,
            format!("{n} tokens are more than the {n_batch} a batch holds")
        );
        assert!(ctx.decode(&tokens(n_batch as usize)).is_ok());
    }
}

#[test]
fn a_prompt_longer_than_the_context_asked_for_is_read_as_a_larger_one_reads_it() {
    let Some(path) = model(STORIES) else { return };
    let _turn = turn();
    // Cut in two, the logits move by their rounding: 0.008 at most here, where
    // the two likeliest tokens of these replies are never nearer than 0.2.
    for n_prompt in [301, 450, 511] {
        let prompt = tokens(n_prompt);
        let read = |n_ctx| {
            let (mut decoder, loaded) = loaded(&path, f16(n_ctx));
            assert!(prompt.len() < loaded.n_ctx as usize, "the engine takes it");
            let mut steps = Vec::new();
            decoder
                .generate(&prompt, &greedy(8), &Abort::new(), &mut |step| {
                    steps.push(step);
                })
                .unwrap_or_else(|e| panic!("{n_prompt} tokens in {n_ctx}: {e}"));
            let processed: Vec<_> = progress(&steps).iter().map(|p| p.processed).collect();
            (processed, pieces(&steps).concat())
        };

        let (steps, reply) = read(300);
        let (whole, at_once) = read(512);

        let n_prompt = u32::try_from(n_prompt).unwrap();
        assert_eq!(steps, [0, 300, n_prompt]);
        assert_eq!(whole, [0, n_prompt]);
        assert_eq!(reply, at_once, "{n_prompt} tokens");
    }
}

/// What a chat of `n_words` words is answered by a phone's runtime that its
/// request asked for `num_ctx` tokens of: the proxy admits a chat's `num_ctx`
/// through this port, and forwards the chat to the target it is given.
async fn chat(path: &Path, num_ctx: u64, n_words: usize) -> Value {
    let mut spec = test_support::model(7, "gemma", 0);
    spec.file_path = path.to_path_buf();
    let catalog = Arc::new(Catalog(vec![spec]));
    let runtime = InProcessRuntime::start(LlamaDecoder::new(), catalog, test_support::device())
        .await
        .expect("the runtime starts");
    let admission = runtime
        .admit("gemma", Some(num_ctx), None, LaunchOverrides::default())
        .await
        .expect("the model is admitted");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let answer = client
        .post(format!("{}/v1/chat/completions", admission.target.base_url))
        .json(&json!({
            "model": "gemma",
            "messages": [{"role": "user", "content": "cat ".repeat(n_words)}],
            "max_tokens": REPLY,
            "temperature": 0,
            "ignore_eos": true,
        }))
        .send()
        .await
        .expect("the shim answers");
    let status = answer.status();
    let body: Value = answer.json().await.expect("JSON");
    runtime.shutdown().await.expect("the shim stops");
    assert_eq!(status, 200, "{body}");
    body
}

#[test]
fn a_chat_asking_for_a_context_under_a_batch_is_answered_past_it() {
    let Some(path) = model(GEMMA) else { return };
    let _turn = turn();
    let tokio = tokio::runtime::Runtime::new().unwrap();

    let answer = tokio.block_on(chat(&path, 300, 400));

    let usage = &answer["usage"];
    let prompt = usage["prompt_tokens"].as_u64().unwrap();
    assert!((301..512).contains(&prompt), "{answer}");
    assert_eq!(usage["completion_tokens"], REPLY, "{answer}");
}
