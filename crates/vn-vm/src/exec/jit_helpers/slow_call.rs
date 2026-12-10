use crate::exec::ctx::ExecCtx;
use vn_jit_image::{NativeShape, SlowCall};
use vn_types::FunctionProto;

#[vn_macros::jit_slow(field = "jit_note_slow_call")]
pub(crate) extern "C" fn jit_note_slow_call(
    ctx: *mut ExecCtx,
    reason: usize,
    proto: usize,
    expected: u64,
) -> usize {
    let ctx_ref = unsafe { &*ctx };
    if let Some(counters) = &ctx_ref.profile.counters {
        counters.record_slow_call(reason);
    }
    if proto != 0
        && let Some(hotspots) = &ctx_ref.profile.hotspots
        && let Some(reason) = SlowCall::ALL.get(reason)
    {
        let callee = unsafe { &*(proto as *const FunctionProto) };
        let signatures = (*reason == SlowCall::SignatureMismatch).then(|| {
            format!(
                "site {} callee {}",
                NativeShape::from_id(expected),
                NativeShape::of_proto(callee)
            )
        });
        hotspots.borrow_mut().record_rejected_callee(
            callee.name.as_deref().unwrap_or("<anonymous>"),
            *reason,
            signatures.unwrap_or_default(),
        );
    }
    0
}
