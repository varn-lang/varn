use super::construct::jit_propagate_error;
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

#[vn_macros::jit_slow(field = "kind_of_val")]
pub(crate) extern "C" fn jit_kind_of_val(ctx: *mut ExecCtx, v_tag: u64, v_payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let v = VmValue::from_raw_parts(v_tag, v_payload);
        let s = crate::exec::advanced::kind_of_val(v, &ctx_ref.heap);
        ctx_ref.jit.native_result = ctx_ref.heap.alloc_str(s);
    }
}

#[vn_macros::jit_slow(field = "kind_test")]
pub(crate) extern "C" fn jit_kind_test(
    ctx: *mut ExecCtx,
    v_tag: u64,
    v_payload: u64,
    kind: u64,
) -> u64 {
    let heap = unsafe { &(*ctx).heap };
    let v = VmValue::from_raw_parts(v_tag, v_payload);
    vn_core::KindQuery::from_bits(kind as u8)
        .is_some_and(|query| crate::exec::advanced::answers(v, query, heap))
        .into()
}

#[vn_macros::jit_slow(field = "type_test")]
pub(crate) extern "C" fn jit_type_test(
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
        let r = crate::exec::advanced::type_test(a, b, &ctx_ref.heap);
        if r {
            1
        } else {
            0
        }
    }
}

#[vn_macros::jit_slow(field = "type_fits")]
pub(crate) extern "C" fn jit_type_fits(
    ctx: *mut ExecCtx,
    v_tag: u64,
    v_payload: u64,
    token_tag: u64,
    token_payload: u64,
) -> u64 {
    let ctx_ref = unsafe { &*ctx };
    let value = VmValue::from_raw_parts(v_tag, v_payload);
    let token = VmValue::from_raw_parts(token_tag, token_payload);
    crate::exec::conform::fits_token(&ctx_ref.heap, ctx_ref.jit.stack_floor, value, token)
        .expect("the constant pool spells the type of every compiled type test")
        .into()
}

#[vn_macros::jit_slow(field = "get_enum_name")]
pub(crate) extern "C" fn jit_get_enum_name(ctx: *mut ExecCtx, val_tag: u64, val_payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let val = VmValue::from_raw_parts(val_tag, val_payload);
        match crate::exec::advanced::get_enum_name(val, &mut ctx_ref.heap) {
            Ok(name) => ctx_ref.jit.native_result = name,
            Err(e) => jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "get_enum_tag")]
pub(crate) extern "C" fn jit_get_enum_tag(ctx: *mut ExecCtx, val_tag: u64, val_payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let val = VmValue::from_raw_parts(val_tag, val_payload);
        match crate::exec::advanced::get_enum_tag(val, &ctx_ref.heap) {
            Ok(tag_val) => ctx_ref.jit.native_result = tag_val,
            Err(e) => jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "is_array")]
pub(crate) extern "C" fn jit_is_array(ctx: *mut ExecCtx, val_tag: u64, val_payload: u64) -> u64 {
    unsafe {
        let ctx_ref = &*ctx;
        let val = VmValue::from_raw_parts(val_tag, val_payload);
        if crate::exec::advanced::is_array(val, &ctx_ref.heap) {
            1
        } else {
            0
        }
    }
}

#[vn_macros::jit_slow(field = "make_enum_variant_const")]
pub(crate) extern "C" fn jit_make_enum_variant_const(
    ctx: *mut ExecCtx,
    closure: *const crate::closure::VmClosure,
    def_idx: usize,
    class_tag: u64,
    class_payload: u64,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let proto = std::rc::Rc::clone(&(*closure).proto);
        let class = VmValue::from_raw_parts(class_tag, class_payload);
        ctx_ref.jit.native_result = ctx_ref
            .make_enum_variant(&proto.chunk.constants, def_idx, class)
            .expect("MakeEnumVariant constant is a variant");
    }
}

#[vn_macros::jit_slow(field = "convert")]
pub(crate) extern "C" fn jit_convert(ctx: *mut ExecCtx, conv: u64, tag: u64, payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let v = VmValue::from_raw_parts(tag, payload);
        let r = match vn_core::ValueConv::from_u8(conv as u8) {
            Some(conv) => crate::exec::convert::convert(conv, v, &mut ctx_ref.heap),
            None => Err(crate::error::RuntimeError::new("convert: bad operand")),
        };
        match r {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => super::construct::jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "stamp")]
pub(crate) extern "C" fn jit_stamp(
    ctx: *mut ExecCtx,
    v_tag: u64,
    v_payload: u64,
    token_tag: u64,
    token_payload: u64,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let value = VmValue::from_raw_parts(v_tag, v_payload);
        let token = VmValue::from_raw_parts(token_tag, token_payload);
        match vn_types::Boundary::stamp(ctx_ref, value, token) {
            Ok(stamped) => ctx_ref.jit.native_result = stamped,
            Err(e) => super::construct::jit_propagate_error(ctx_ref, e.into()),
        }
    }
}
