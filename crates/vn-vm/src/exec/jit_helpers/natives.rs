use super::construct::jit_propagate_error;
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;
use vn_types::NativeCallee;

#[vn_macros::jit_slow(field = "jit_call_native_window")]
pub(crate) extern "C" fn jit_call_native_window(
    ctx: *mut ExecCtx,
    callee: *const NativeCallee,
    window: *const VmValue,
    total: usize,
) {
    unsafe {
        call_and_settle(
            &mut *ctx,
            *callee,
            std::slice::from_raw_parts(window, total),
        );
    }
}

#[vn_macros::jit_slow(field = "jit_call_native_spread_window")]
pub(crate) extern "C" fn jit_call_native_spread_window(
    ctx: *mut ExecCtx,
    callee: *const NativeCallee,
    window: *const VmValue,
    total: usize,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let staged = std::slice::from_raw_parts(window, total);
        let mut args = vec![staged[0]];
        crate::exec::calls::push_spread_elements(&mut ctx_ref.heap, staged[1], &mut args);
        call_and_settle(ctx_ref, *callee, &args);
    }
}

#[inline(always)]
unsafe fn call_and_settle(ctx: &mut ExecCtx, callee: NativeCallee, args: &[VmValue]) {
    ctx.record_call_native(callee.func, None);
    match ctx
        .native_outcome(callee.func, callee.mask, args)
        .into_result()
    {
        Ok(value) => ctx.jit.native_result = value,
        Err(err) => unsafe {
            jit_propagate_error(ctx, crate::error::RuntimeError::from(err));
        },
    }
}
