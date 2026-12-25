use super::construct::jit_propagate_error;
use crate::exec::ctx::ExecCtx;
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;

#[vn_macros::jit_slow(field = "intrinsic_window")]
pub(crate) extern "C" fn jit_intrinsic_window(
    ctx: *mut ExecCtx,
    wire_byte: usize,
    window: *const VmValue,
    count: usize,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let args = std::slice::from_raw_parts(window, count);
        match crate::exec::intrinsics::dispatch(wire_byte as u8, args) {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "str_char_code_at")]
pub(crate) extern "C" fn jit_str_char_code_at(
    ctx: *mut ExecCtx,
    recv_tag: u64,
    recv_payload: u64,
    pos_tag: u64,
    pos_payload: u64,
) -> i64 {
    unsafe {
        let ctx_ref = &mut *ctx;
        let receiver = VmValue::from_raw_parts(recv_tag, recv_payload);
        let index = ctx_ref
            .heap
            .as_int(VmValue::from_raw_parts(pos_tag, pos_payload));
        match crate::exec::collections::char_code_at(&ctx_ref.heap, receiver, index) {
            Ok(code) => code,
            Err(e) => {
                super::construct::jit_propagate_error(ctx_ref, e);
                0
            }
        }
    }
}

#[vn_macros::jit_slow(field = "str_char_at")]
pub(crate) extern "C" fn jit_str_char_at(
    ctx: *mut ExecCtx,
    recv_tag: u64,
    recv_payload: u64,
    pos_tag: u64,
    pos_payload: u64,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let text = VmValue::from_raw_parts(recv_tag, recv_payload);
        let index = ctx_ref
            .heap
            .as_int(VmValue::from_raw_parts(pos_tag, pos_payload));
        match crate::exec::collections::char_index(&ctx_ref.heap, text, index) {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => super::construct::jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "str_step")]
pub(crate) extern "C" fn jit_str_step(
    ctx: *mut ExecCtx,
    text_tag: u64,
    text_payload: u64,
    offset: usize,
) -> i64 {
    unsafe {
        let text = VmValue::from_raw_parts(text_tag, text_payload);
        let mut short = [0u8; vn_types::vm_value::SSO_MAX_LEN];
        borrow_str_fast(text, &(*ctx).heap, &mut short)
            .map_or(vn_core::char_step::STEP_END, |text| {
                vn_core::char_step::step_at(text, offset)
            })
    }
}

#[vn_macros::jit_slow(field = "str_ascii_bytes")]
pub(crate) extern "C" fn jit_str_ascii_bytes(
    ctx: *mut ExecCtx,
    recv_tag: u64,
    recv_payload: u64,
) -> *const u8 {
    unsafe {
        let receiver = VmValue::from_raw_parts(recv_tag, recv_payload);
        match ascii_view(&(*ctx).heap, receiver) {
            Some(s) => s.as_ptr(),
            None => std::ptr::null(),
        }
    }
}

#[vn_macros::jit_slow(field = "str_ascii_len")]
pub(crate) extern "C" fn jit_str_ascii_len(
    ctx: *mut ExecCtx,
    recv_tag: u64,
    recv_payload: u64,
) -> i64 {
    unsafe {
        let receiver = VmValue::from_raw_parts(recv_tag, recv_payload);
        ascii_view(&(*ctx).heap, receiver).map_or(0, |s| s.len() as i64)
    }
}

#[inline]
fn ascii_view(heap: &crate::heap::Heap, receiver: VmValue) -> Option<&str> {
    if !receiver.is_heap() {
        return None;
    }
    let Some(crate::heap::HeapObj::Str(_, h)) = heap.get(receiver.as_heap()) else {
        return None;
    };

    h.is_ascii().then(|| h.as_str())
}

#[inline(always)]
pub(super) unsafe fn borrow_str_fast<'a>(
    v: VmValue,
    heap: &'a Heap,
    buf: &'a mut [u8; vn_types::vm_value::SSO_MAX_LEN],
) -> Option<&'a str> {
    if v.is_sso() {
        return Some(v.sso_as_str(buf));
    }
    if v.is_heap()
        && let Some(HeapObj::Str(_, h)) = heap.get(v.as_heap())
    {
        return Some(h.as_str());
    }
    None
}
