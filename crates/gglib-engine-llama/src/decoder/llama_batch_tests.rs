//! How a prompt is cut into llama.cpp's batches: the reply after it is the
//! one the same tokens give when they are read cold, however they were cut,
//! and after a batch llama.cpp aborted or did not take.

use std::path::Path;
use std::sync::Arc;

use super::llama_tests::{GEMMA, STORIES, f16, greedy, loaded, model, turn};
use super::{DEFAULT_GPU_LAYERS, LlamaDecoder, N_BATCH, Read};
use crate::decoder::{Abort, Decoder as _, DecoderError, Sampling, Step, Token};
use crate::sys::{self, Context, Model, Sampler};

/// Tokens sampled after a prompt.
pub(super) const REPLY: i32 = 16;

/// The context stories260K is read in.
const CTX: u32 = 2048;

/// The decoder's batch, as a length.
const STEP: usize = N_BATCH as usize;

/// `n` ordinary tokens of either model's vocabulary, the same for the same
/// `n`.
pub(super) fn tokens(n: usize) -> Vec<Token> {
    (0..n)
        .map(|i| 260 + Token::try_from(i * 7 % 200).unwrap())
        .collect()
}

/// A reply drawn from the whole vocabulary, which one token of the prompt
/// read otherwise changes. It is the same reply only from the same bits of
/// logits, so it is asked of two readings whose batches are cut in the same
/// places, in one process on one device, and of no stored one.
fn drawn() -> Sampling {
    Sampling {
        temperature: 2.0,
        top_k: 0,
        top_p: 1.0,
        min_p: 0.0,
        seed: 7,
        ..greedy(REPLY)
    }
}

/// The reply to `prompt` read by a context of its own of `n_ctx` tokens,
/// `step` tokens a batch, on the device the decoder reads on. One token a
/// batch is the plainest reading there is: a batch's first token is its last,
/// and its one position the next.
fn read_cold(
    path: &Path,
    n_ctx: u32,
    prompt: &[Token],
    step: usize,
    sampling: &Sampling,
) -> String {
    let _backend = sys::Backend::acquire();
    let model =
        Arc::new(Model::load(path, DEFAULT_GPU_LAYERS, &Abort::new(), &mut |_| {}).unwrap());
    let mut ctx = Context::new(Arc::clone(&model), n_ctx, N_BATCH, None, "f16", "f16").unwrap();
    for batch in prompt.chunks(step) {
        ctx.decode(batch).expect("a batch is read");
    }
    let mut sampler = Sampler::new(&model, sampling).unwrap();
    let mut reply = Vec::new();
    for _ in 0..REPLY {
        let token = sampler.sample(&mut ctx);
        reply.extend(model.piece(token, false));
        ctx.decode(&[token]).expect("a sampled token is read");
    }
    String::from_utf8_lossy(&reply).into_owned()
}

/// The decoder's reply to `prompt`, and the tokens its KV cache kept for it.
pub(super) fn reply(
    decoder: &mut LlamaDecoder,
    prompt: &[Token],
    sampling: &Sampling,
) -> (String, u32) {
    let mut text = String::new();
    let finished = decoder
        .generate(prompt, sampling, &Abort::new(), &mut |step| {
            if let Step::Piece(piece) = step {
                text.push_str(&piece);
            }
        })
        .expect("the generation runs");
    (text, finished.cached_tokens)
}

#[test]
fn a_prompt_longer_than_a_batch_is_read_as_it_is_in_smaller_ones() {
    let Some(path) = model(STORIES) else { return };
    let _turn = turn();
    // Another cut moves the logits by their rounding: 0.0066 at most here,
    // where the two likeliest tokens are never nearer than 0.45, so the
    // greedy reply is the same and a drawn one need not be.
    let greedy = greedy(REPLY);
    // Two full batches, and one of more than a token.
    let prompt = tokens(2 * STEP + 100);
    let one_by_one = read_cold(&path, CTX, &prompt, 1, &greedy);

    assert_eq!(read_cold(&path, CTX, &prompt, 100, &greedy), one_by_one);
    let (mut decoder, _) = loaded(&path, f16(CTX));
    assert_eq!(reply(&mut decoder, &prompt, &greedy), (one_by_one, 0));
}

/// A row of logits is a float a vocabulary token, 1 MiB of tinygemma3's, so
/// a row for each token of a batch is memory a phone does not have.
#[test]
fn a_batch_keeps_logits_for_its_last_token_alone() {
    let Some(path) = model(STORIES) else { return };
    let _turn = turn();
    let (mut decoder, _) = loaded(&path, f16(CTX));
    let ctx = &mut decoder.held.as_mut().unwrap().ctx;

    for n in [STEP, 2, 1, 100] {
        ctx.decode(&tokens(n)).expect("a batch is read");
        assert!(ctx.only_the_last_has_logits(n), "a batch of {n}");
    }
}

#[test]
fn a_prefix_cut_back_and_read_on_is_read_as_a_cold_prompt_is() {
    let Some(path) = model(STORIES) else { return };
    let _turn = turn();
    let (mut decoder, _) = loaded(&path, f16(CTX));
    let first = tokens(700);
    reply(&mut decoder, &first, &drawn());
    let mut second = first[..STEP].to_vec();
    second.extend(tokens(150).iter().rev());

    let afresh = &first[1..];

    let read_on = reply(&mut decoder, &second, &drawn());
    let read_afresh = reply(&mut decoder, afresh, &drawn());

    let cold = read_cold(&path, CTX, &second, STEP, &drawn());
    assert_eq!(read_on, (cold, N_BATCH));
    let cold = read_cold(&path, CTX, afresh, STEP, &drawn());
    assert_eq!(read_afresh, (cold, 0), "nothing shared, so all of it cut");
}

#[test]
fn a_batch_aborted_part_way_leaves_the_ones_before_it_to_read_on_from() {
    let Some(path) = model(STORIES) else { return };
    let _turn = turn();
    let (mut decoder, _) = loaded(&path, f16(CTX));
    let prompt = tokens(700);
    let (first, second) = prompt.split_at(STEP);
    let held = decoder.held.as_mut().unwrap();
    assert_eq!(held.decode(first), Ok(Read::All));
    let abort = Abort::new();
    held.ctx.watch(&abort);
    abort.raise();

    assert_eq!(held.decode(second), Ok(Read::Aborted));

    assert_eq!(held.cache, first, "the batch before it is kept");
    let read_on = reply(&mut decoder, &prompt, &drawn());
    let cold = read_cold(&path, CTX, &prompt, STEP, &drawn());
    assert_eq!(read_on, (cold, N_BATCH));
}

#[test]
fn a_batch_llama_does_not_take_is_refused_with_nothing_read() {
    let Some(path) = model(STORIES) else { return };
    let _turn = turn();
    let (mut decoder, _) = loaded(&path, f16(CTX));
    let prompt = tokens(700);
    let first = &prompt[..STEP];
    let refusals = [
        (
            tokens(513),
            "513 tokens are more than the 512 a batch holds",
        ),
        // stories260K's vocabulary is 512 tokens.
        (vec![260, 512, 261], "invalid token[1] = 512"),
        (vec![260, -1], "invalid token[1] = -1"),
        (Vec::new(), "no tokens to decode"),
    ];
    let cold = read_cold(&path, CTX, &prompt, STEP, &drawn());

    for (batch, why) in refusals {
        let held = decoder.held.as_mut().unwrap();
        assert!(held.ctx.keep(0));
        held.cache.clear();
        assert_eq!(held.decode(first), Ok(Read::All));

        let refused = held.decode(&batch);

        assert_eq!(refused, Err(DecoderError::Decode(why.to_owned())));
        assert_eq!(held.cache, first, "{why}");
        // The KV cache holds what the record does, and the next batch has
        // none of the refused one's tokens.
        let read_on = reply(&mut decoder, &prompt, &drawn());
        assert_eq!(read_on, (cold.clone(), N_BATCH), "{why}");
    }
}

#[test]
fn tinygemma3_cut_back_to_its_window_and_read_on_past_it_is_read_as_a_cold_prompt_is() {
    let Some(path) = model(GEMMA) else { return };
    let _turn = turn();
    let (mut decoder, _) = loaded(&path, f16(8192));
    let window = decoder.held.as_ref().unwrap().n_swa;
    assert_eq!(window % N_BATCH, 0, "a batch ends where the prompt is cut");
    let first = tokens(window as usize + 300);
    reply(&mut decoder, &first, &drawn());
    let mut second = first[..window as usize].to_vec();
    second.extend(tokens(200).iter().rev());

    let read_on = reply(&mut decoder, &second, &drawn());

    let cold = read_cold(&path, 8192, &second, STEP, &drawn());
    assert_eq!(read_on, (cold, window));
}
