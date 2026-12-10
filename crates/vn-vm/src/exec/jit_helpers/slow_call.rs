use crate::exec::ctx::ExecCtx;

#[vn_macros::jit_slow(field = "jit_note_slow_call")]
pub(crate) extern "C" fn jit_note_slow_call(ctx: *mut ExecCtx, reason: usize) -> usize {
    let ctx_ref = unsafe { &*ctx };
    if let Some(counters) = &ctx_ref.profile.counters {
        counters.record_slow_call(reason);
    }
    0
}
