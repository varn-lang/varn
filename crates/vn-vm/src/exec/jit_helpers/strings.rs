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

#[vn_macros::jit_slow(field = "str_append")]
pub(crate) extern "C" fn jit_str_append(
    ctx: *mut ExecCtx,
    into_tag: u64,
    into_payload: u64,
    piece_tag: u64,
    piece_payload: u64,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let into = VmValue::from_raw_parts(into_tag, into_payload);
        let piece = VmValue::from_raw_parts(piece_tag, piece_payload);
        match crate::exec::strings::str_append(into, piece, &mut ctx_ref.heap) {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "str_own")]
pub(crate) extern "C" fn jit_str_own(ctx: *mut ExecCtx, tag: u64, payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let text = VmValue::from_raw_parts(tag, payload);
        ctx_ref.jit.native_result = crate::exec::strings::str_own(text, &mut ctx_ref.heap);
    }
}

#[vn_macros::jit_slow(field = "str_length")]
pub(crate) extern "C" fn jit_str_length(ctx: *mut ExecCtx, v_tag: u64, v_payload: u64) -> i64 {
    unsafe { (*ctx).str_length(VmValue::from_raw_parts(v_tag, v_payload)) }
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
        && let Some(HeapObj::Str(_, long)) = ctx.heap.get(text.as_heap())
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
