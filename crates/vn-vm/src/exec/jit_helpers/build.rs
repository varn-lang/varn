use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

#[vn_macros::jit_slow(field = "build_str")]
pub(crate) extern "C" fn jit_build_str(ctx: *mut ExecCtx, parts_ptr: *const VmValue, count: usize) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let parts = std::slice::from_raw_parts(parts_ptr, count);
        match crate::exec::strings::str_concat_parts(parts, &mut ctx_ref.heap) {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => super::construct::jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "build_array_window")]
pub(crate) extern "C" fn jit_build_array_window(
    ctx: *mut ExecCtx,
    parts_ptr: *const VmValue,
    count: usize,
    storage: u64,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let parts = std::slice::from_raw_parts(parts_ptr, count);
        let storage =
            vn_core::ArrayStorage::from_bits(storage as u8).unwrap_or(vn_core::ArrayStorage::Boxed);
        ctx_ref.jit.native_result = ctx_ref.heap.alloc_array_slice_vm(storage, parts);
    }
}

#[vn_macros::jit_slow(field = "build_tuple_window")]
pub(crate) extern "C" fn jit_build_tuple_window(
    ctx: *mut ExecCtx,
    parts_ptr: *const VmValue,
    count: usize,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let parts = std::slice::from_raw_parts(parts_ptr, count);
        ctx_ref.jit.native_result = ctx_ref.heap.alloc_tuple_slice_vm(parts);
    }
}

#[vn_macros::jit_slow(field = "new_variant_window")]
pub(crate) extern "C" fn jit_new_variant_window(
    ctx: *mut ExecCtx,
    payload: *const VmValue,
    count: usize,
    template_tag: u64,
    template_payload: u64,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let payload = std::slice::from_raw_parts(payload, count);
        let template = VmValue::from_raw_parts(template_tag, template_payload);
        match ctx_ref.new_variant(template, payload.iter().copied()) {
            Ok(built) => ctx_ref.jit.native_result = built,
            Err(e) => super::construct::jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "build_empty_object")]
pub(crate) extern "C" fn jit_build_empty_object(ctx: *mut ExecCtx) {
    unsafe {
        let ctx_ref = &mut *ctx;
        ctx_ref.jit.native_result = ctx_ref.heap.alloc_object();
    }
}

#[vn_macros::jit_slow(field = "build_map_window")]
pub(crate) extern "C" fn jit_build_map_window(
    ctx: *mut ExecCtx,
    pairs_ptr: *const VmValue,
    count: usize,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let parts = std::slice::from_raw_parts(pairs_ptr, count * 2);
        let map = ctx_ref.heap.alloc_map_sized(count);
        for i in 0..count {
            let key = ctx_ref.heap.canonical_map_key(parts[i * 2]);
            ctx_ref.heap.map_put(map, key, parts[i * 2 + 1]);
        }
        ctx_ref.jit.native_result = map;
    }
}

#[vn_macros::jit_slow(field = "build_object_window")]
pub(crate) extern "C" fn jit_build_object_window(
    ctx: *mut ExecCtx,
    vals_ptr: *const VmValue,
    count: usize,
    shape: *const vn_types::Shape,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let vals = std::slice::from_raw_parts(vals_ptr, count);
        let shape = std::mem::ManuallyDrop::new(std::rc::Rc::from_raw(shape));
        let out = crate::exec::collections::build_with_shape_slice(
            (*shape).clone(),
            vals,
            &mut ctx_ref.heap,
        );
        ctx_ref.jit.native_result = out;
    }
}

#[vn_macros::jit_slow(field = "range")]
pub(crate) extern "C" fn jit_range(
    ctx: *mut ExecCtx,
    start_tag: u64,
    start_payload: u64,
    end_tag: u64,
    end_payload: u64,
    flag: usize,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let start_val = VmValue::from_raw_parts(start_tag, start_payload);
        let end_val = VmValue::from_raw_parts(end_tag, end_payload);
        let mut temp = vec![start_val, end_val];
        match crate::exec::method_bind::invoke_runtime_static(
            vn_core::well_known::RUNTIME_RANGE,
            &mut temp,
            &mut ctx_ref.heap,
            flag as u16,
        ) {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => panic!("JIT range failed: {:?}", e),
        }
    }
}

#[vn_macros::jit_slow(field = "wrap_spread")]
pub(crate) extern "C" fn jit_wrap_spread(ctx: *mut ExecCtx, val_tag: u64, val_payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let val = VmValue::from_raw_parts(val_tag, val_payload);
        ctx_ref.jit.native_result = ctx_ref.heap.alloc_spread(val);
    }
}
