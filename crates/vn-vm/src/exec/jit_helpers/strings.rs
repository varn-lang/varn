use super::construct::jit_propagate_error;
use crate::error::{RuntimeError, VmResult};
use crate::exec::ctx::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use vn_types::NativeError;

#[vn_macros::jit_slow(field = "str_concat")]
pub(crate) extern "C" fn jit_str_concat(
    ctx: *mut ExecCtx,
    a_tag: u64,
    a_payload: u64,
    b_tag: u64,
    b_payload: u64,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let a = VmValue::from_raw_parts(a_tag, a_payload);
        let b = VmValue::from_raw_parts(b_tag, b_payload);
        match crate::exec::strings::str_concat(a, b, &mut ctx_ref.heap) {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "str_length")]
pub(crate) extern "C" fn jit_str_length(ctx: *mut ExecCtx, v_tag: u64, v_payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let v = VmValue::from_raw_parts(v_tag, v_payload);
        match ctx_ref.exec_str_length(v) {
            Ok(len) => ctx_ref.jit.native_result = len,
            Err(e) => jit_propagate_error(ctx_ref, e),
        }
    }
}

#[inline(always)]
fn bound(value: VmValue) -> VmResult<i64> {
    if value.is_int() {
        Ok(value.as_int())
    } else {
        Err(RuntimeError::new(format!("expected int, got {value:?}")))
    }
}

#[inline(always)]
fn text_range(
    ctx: &mut ExecCtx,
    text: VmValue,
    start: VmValue,
    end: Option<VmValue>,
    range: impl Fn(&str, bool, i64, Option<i64>) -> Result<(usize, usize), String>,
) -> VmResult<VmValue> {
    let start = bound(start)?;
    let end = end.filter(|e| !e.is_null()).map(bound).transpose()?;
    let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
    let (written, ascii) = if text.is_sso() {
        let short = text.sso_as_str(&mut buf);
        (short, short.is_ascii())
    } else if text.is_heap()
        && let Some(HeapObj::Str(long)) = ctx.heap.get(text.as_heap())
    {
        (long.as_str(), long.is_ascii())
    } else {
        return Err(RuntimeError::new(format!("expected str, got {text:?}")));
    };
    let (from, to) = range(written, ascii, start, end)
        .map_err(|message| RuntimeError::from(NativeError::range_error(message)))?;
    Ok(ctx.heap.alloc_str_view_of(text, from, to - from))
}

#[inline(always)]
fn cut_text(
    ctx: &mut ExecCtx,
    text: VmValue,
    start: VmValue,
    end: Option<VmValue>,
    range: impl Fn(&str, bool, i64, Option<i64>) -> Result<(usize, usize), String>,
) {
    match text_range(ctx, text, start, end, range) {
        Ok(cut) => ctx.jit.native_result = cut,
        Err(e) => unsafe { jit_propagate_error(ctx, e) },
    }
}

#[vn_macros::jit_slow(field = "str_substring")]
pub(crate) extern "C" fn jit_str_substring(
    ctx: *mut ExecCtx,
    s_tag: u64,
    s_payload: u64,
    start_tag: u64,
    start_payload: u64,
    has_end: u64,
    end_tag: u64,
    end_payload: u64,
) {
    unsafe {
        let text = VmValue::from_raw_parts(s_tag, s_payload);
        let start = VmValue::from_raw_parts(start_tag, start_payload);
        let end = (has_end != 0).then(|| VmValue::from_raw_parts(end_tag, end_payload));
        cut_text(
            &mut *ctx,
            text,
            start,
            end,
            vn_types::str_util::substring_bytes,
        );
    }
}

#[vn_macros::jit_slow(field = "str_slice_range")]
pub(crate) extern "C" fn jit_str_slice_range(
    ctx: *mut ExecCtx,
    s_tag: u64,
    s_payload: u64,
    start_tag: u64,
    start_payload: u64,
    has_end: u64,
    end_tag: u64,
    end_payload: u64,
) {
    unsafe {
        let text = VmValue::from_raw_parts(s_tag, s_payload);
        let start = VmValue::from_raw_parts(start_tag, start_payload);
        let end = (has_end != 0).then(|| VmValue::from_raw_parts(end_tag, end_payload));
        cut_text(&mut *ctx, text, start, end, vn_types::str_util::slice_bytes);
    }
}
