use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

#[vn_macros::jit_slow(field = "op_in")]
pub(crate) extern "C" fn jit_op_in(
    ctx: *mut ExecCtx,
    a_tag: u64,
    a_payload: u64,
    b_tag: u64,
    b_payload: u64,
) -> u64 {
    unsafe {
        let ctx_ref = &*ctx;
        let a = VmValue::from_raw_parts(a_tag, a_payload);
        let b = VmValue::from_raw_parts(b_tag, b_payload);
        u64::from(crate::exec::advanced::op_in(a, b, &ctx_ref.heap))
    }
}
