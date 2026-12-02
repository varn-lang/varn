use crate::exec::ctx::ExecCtx;

#[inline(always)]
pub(crate) unsafe fn jit_propagate_error(ctx: &mut ExecCtx, mut e: crate::error::RuntimeError) {
    if e.frames.is_empty() {
        ctx.frames.settle();
        e.frames = crate::exec::exceptions::collect_frames(&ctx.frames);
    }
    ctx.jit.native_result = crate::exec::exceptions::thrown_value_for(&e, &mut ctx.heap);
    ctx.jit.panic_error = Some(ctx.jit.native_result);
    ctx.jit.panic_obj = Some(e);
    ctx.jit.error_flag = 1;
}
