use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;
use vn_types::vm_value::KIND_HEAP;

#[vn_macros::jit_slow(field = "map_set")]
pub(crate) unsafe extern "C" fn jit_map_set(
    ctx: *mut ExecCtx,
    map: u64,
    key_tag: u64,
    value_tag: u64,
    key_payload: u64,
    value_payload: u64,
) {
    unsafe { &mut *ctx }.store_in_map(
        VmValue::from_raw_parts(KIND_HEAP, map),
        VmValue::from_raw_parts(key_tag, key_payload),
        VmValue::from_raw_parts(value_tag, value_payload),
    );
}

#[vn_macros::jit_slow(field = "set_add")]
pub(crate) unsafe extern "C" fn jit_set_add(
    ctx: *mut ExecCtx,
    set: u64,
    item_tag: u64,
    item_payload: u64,
) {
    unsafe { &mut *ctx }.store_in_set(
        VmValue::from_raw_parts(KIND_HEAP, set),
        VmValue::from_raw_parts(item_tag, item_payload),
    );
}
