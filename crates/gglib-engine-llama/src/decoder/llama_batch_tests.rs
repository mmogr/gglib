//! How a prompt is cut into llama.cpp's batches: what follows it is what
//! follows the same tokens read cold, however they were cut, and after a batch
//! llama.cpp aborted or did not take.
//!
//! A decode call costs more than its tokens where llama.cpp has more threads
//! than there are cores, so the batches here are a few tokens, the prompts a
//! few batches, and a reading is told apart by the logits it ends on and not
//! by a reply.

use std::path::Path;
use std::sync::Arc;

use tempfile::TempDir;

use super::llama_tests::{GEMMA, STORIES, f16, greedy, loaded, model, turn};
use super::{LlamaDecoder, Read};
use crate::decoder::{Abort, Decoder as _, DecoderError, Sampling, Step, Token};
use crate::sys::{Context, Model, Sampler};

/// The context stories260K is read in.
const CTX: u32 = 256;

/// The tokens a batch holds here.
const STEP: usize = 16;

/// `n` ordinary tokens of either model's vocabulary, the same for the same
/// `n`.
pub(super) fn tokens(n: usize) -> Vec<Token> {
    (0..n)
        .map(|i| 260 + Token::try_from(i * 7 % 200).unwrap())
        .collect()
}

/// A context of its own over `model`, `n_batch` tokens a batch.
fn context(model: &Arc<Model>, n_batch: usize) -> Context {
    let n_batch = u32::try_from(n_batch).unwrap();
    Context::new(Arc::clone(model), CTX, n_batch, None, "f16", "f16").unwrap()
}

/// A decoder over stories260K whose context reads [`STEP`] tokens a batch.
fn decoder() -> Option<LlamaDecoder> {
    let (mut decoder, _) = loaded(&model(STORIES)?, f16(CTX));
    rebatch(&mut decoder, STEP);
    Some(decoder)
}

/// The decoder given a context that has read nothing, `step` tokens a batch.
fn rebatch(decoder: &mut LlamaDecoder, step: usize) {
    let held = decoder.held.as_mut().unwrap();
    held.ctx = context(held.ctx.model(), step);
    held.cache.clear();
}

/// Draws from the logits of the last token `ctx` read, which another token
/// before it would change. They are the same draws only from the same bits,
/// so they are compared between readings whose batches are cut in the same
/// places, in one process on one device, and with no stored ones.
fn drawn(ctx: &mut Context) -> Vec<Token> {
    let sampling = Sampling {
        temperature: 2.0,
        top_k: 0,
        top_p: 1.0,
        min_p: 0.0,
        seed: 7,
        ..greedy(-1)
    };
    let mut sampler = Sampler::new(ctx.model(), &sampling).unwrap();
    (0..64).map(|_| sampler.sample(ctx)).collect()
}

/// [`drawn`] after `prompt` read by a context of its own, over the model the
/// decoder holds, [`STEP`] tokens a batch.
fn drawn_cold(decoder: &LlamaDecoder, prompt: &[Token]) -> Vec<Token> {
    let held = decoder.held.as_ref().unwrap();
    let mut ctx = context(held.ctx.model(), STEP);
    for batch in prompt.chunks(STEP) {
        ctx.decode(batch).expect("a batch is read");
    }
    drawn(&mut ctx)
}

/// [`drawn`] after the decoder read `prompt`, and the tokens its KV cache kept
/// for it.
fn read(decoder: &mut LlamaDecoder, prompt: &[Token]) -> (Vec<Token>, u32) {
    let finished = decoder
        .generate(prompt, &greedy(0), &Abort::new(), &mut |_| {})
        .expect("the prompt is read");
    let ctx = &mut decoder.held.as_mut().unwrap().ctx;
    (drawn(ctx), finished.cached_tokens)
}

#[test]
fn a_prompt_longer_than_a_batch_is_read_as_it_is_in_one() {
    let _turn = turn();
    // Two full batches, and one of more than a token.
    let prompt = tokens(2 * STEP + 8);
    let Some(mut decoder) = decoder() else {
        return;
    };
    let mut reply = |step| {
        rebatch(&mut decoder, step);
        let mut text = String::new();
        decoder
            .generate(&prompt, &greedy(4), &Abort::new(), &mut |said| {
                if let Step::Piece(piece) = said {
                    text.push_str(&piece);
                }
            })
            .expect("the generation runs");
        text
    };

    // Another cut moves the logits by their rounding: 0.0012 at most here,
    // where the two likeliest tokens are never nearer than 1.07, so the greedy
    // reply is the same and a drawn one need not be.
    let whole = reply(prompt.len());
    assert_eq!(reply(STEP), whole);
    assert_eq!(reply(11), whole);
}

/// A row of logits is a float a vocabulary token, 1 MiB of tinygemma3's, so
/// a row for each token of a batch is memory a phone does not have.
#[test]
fn a_batch_keeps_logits_for_its_last_token_alone() {
    let _turn = turn();
    let Some(mut decoder) = decoder() else {
        return;
    };
    let ctx = &mut decoder.held.as_mut().unwrap().ctx;

    for n in [STEP, 2] {
        ctx.decode(&tokens(n)).expect("a batch is read");
        assert!(ctx.only_the_last_has_logits(n), "a batch of {n}");
    }
}

#[test]
fn a_prefix_cut_back_and_read_on_is_read_as_a_cold_prompt_is() {
    let _turn = turn();
    let Some(mut decoder) = decoder() else {
        return;
    };
    let first = tokens(STEP + 8);
    read(&mut decoder, &first);
    let mut second = first[..STEP].to_vec();
    second.extend(tokens(10).iter().rev());
    let afresh = &first[1..9];

    let read_on = read(&mut decoder, &second);
    let read_afresh = read(&mut decoder, afresh);

    assert_eq!(read_on, (drawn_cold(&decoder, &second), 16));
    let cold = drawn_cold(&decoder, afresh);
    assert_eq!(read_afresh, (cold, 0), "nothing shared, so all of it cut");
}

#[test]
fn a_batch_aborted_part_way_leaves_the_ones_before_it_to_read_on_from() {
    let _turn = turn();
    let Some(mut decoder) = decoder() else {
        return;
    };
    let prompt = tokens(STEP + 8);
    let (first, second) = prompt.split_at(STEP);
    let held = decoder.held.as_mut().unwrap();
    assert_eq!(held.decode(first), Ok(Read::All));
    let abort = Abort::new();
    held.ctx.watch(&abort);
    abort.raise();

    assert_eq!(held.decode(second), Ok(Read::Aborted));

    assert_eq!(held.cache, first, "the batch before it is kept");
    let read_on = read(&mut decoder, &prompt);
    assert_eq!(read_on, (drawn_cold(&decoder, &prompt), 16));
}

#[test]
fn a_batch_llama_does_not_take_is_refused_with_nothing_read() {
    let _turn = turn();
    let Some(mut decoder) = decoder() else {
        return;
    };
    let prompt = tokens(STEP + 8);
    let first = &prompt[..STEP];
    let refusals = [
        (tokens(17), "17 tokens are more than the 16 a batch holds"),
        // stories260K's vocabulary is 512 tokens.
        (vec![260, 512, 261], "invalid token[1] = 512"),
        (vec![260, -1], "invalid token[1] = -1"),
        (Vec::new(), "no tokens to decode"),
    ];
    let cold = drawn_cold(&decoder, &prompt);
    let held = decoder.held.as_mut().unwrap();
    assert_eq!(held.decode(first), Ok(Read::All));

    for (batch, why) in refusals {
        let held = decoder.held.as_mut().unwrap();
        assert!(held.ctx.keep(16));
        held.cache.truncate(STEP);

        let refused = held.decode(&batch);

        assert_eq!(refused, Err(DecoderError::Decode(why.to_owned())));
        assert_eq!(held.cache, first, "{why}");
        // The KV cache holds what the record does, and the next batch has
        // none of the refused one's tokens.
        let read_on = read(&mut decoder, &prompt);
        assert_eq!(read_on, (cold.clone(), 16), "{why}");
    }
}

/// A copy of the GGUF at `path` whose attention slides over `window` tokens:
/// its own 4096 are too many to read past on a small machine.
fn with_window(path: &Path, window: u32) -> TempDir {
    let mut gguf = std::fs::read(path).unwrap();
    // A key, then the type of its value (4: u32), then the value.
    let key = b"gemma3.attention.sliding_window\x04\0\0\0";
    let at = gguf.windows(key.len()).position(|bytes| bytes == key);
    let value = at.expect("tinygemma3 has a sliding window") + key.len();
    gguf[value..value + 4].copy_from_slice(&window.to_le_bytes());
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(GEMMA), gguf).unwrap();
    dir
}

/// The first reading is a cold one, so what is read on is held to it.
#[test]
fn tinygemma3_cut_back_to_its_window_and_read_on_past_it_is_read_as_it_was_cold() {
    let Some(path) = model(GEMMA) else { return };
    let _turn = turn();
    let dir = with_window(&path, 32);
    let (mut decoder, _) = loaded(&dir.path().join(GEMMA), f16(CTX));
    rebatch(&mut decoder, STEP);
    assert_eq!(decoder.held.as_ref().unwrap().n_swa, 32);
    let first = tokens(40);
    let mut second = first[..32].to_vec();
    second.extend(tokens(6).iter().rev());

    let (cold, _) = read(&mut decoder, &first);
    let (other, kept) = read(&mut decoder, &second);
    let read_on = read(&mut decoder, &first);

    assert_eq!(kept, 32);
    assert_ne!(other, cold, "another prompt draws otherwise");
    assert_eq!(read_on, (cold, 32));
}
