//! Which tokens of a decode llama.cpp kept logits for. Only tests ask, so
//! llama.h's two functions are declared here and not reached through the
//! shim, which the app links.

use std::marker::{PhantomData, PhantomPinned};

use super::Context;

/// `struct llama_context`, only ever pointed at.
#[repr(C)]
struct LlamaContext {
    _opaque: [u8; 0],
    _marker: PhantomData<(*mut u8, PhantomPinned)>,
}

#[expect(
    unsafe_code,
    reason = "two of llama.h's functions, as it declares them"
)]
unsafe extern "C" {
    /// The first row of logits the last decode kept.
    fn llama_get_logits(ctx: *mut LlamaContext) -> *mut f32;
    /// The row kept for the token at `i` of the last batch. A token with none
    /// is an error llama.cpp logs and answers with NULL, or, built without
    /// `NDEBUG`, ends the process on.
    fn llama_get_logits_ith(ctx: *mut LlamaContext, i: i32) -> *mut f32;
}

impl Context {
    /// Whether the last decode, of `n_tokens` tokens, kept logits for its
    /// last token alone. Rows are kept in the batch's order, so the last
    /// token's is the first row when no token before it has one. Where it has
    /// one, llama.cpp is asked for nothing it did not keep.
    #[expect(
        unsafe_code,
        reason = "the context is live, and the rows are compared by address, not read"
    )]
    pub(crate) fn only_the_last_has_logits(&mut self, n_tokens: usize) -> bool {
        let last = i32::try_from(n_tokens - 1).unwrap();
        // SAFETY: the context is live, and gglib_llama.c holds a
        // gglib_context's first field to be its llama_context.
        let (first_row, last_row) = unsafe {
            let ctx = *self.raw.as_ptr().cast::<*mut LlamaContext>();
            (llama_get_logits(ctx), llama_get_logits_ith(ctx, last))
        };
        !last_row.is_null() && last_row == first_row
    }
}
