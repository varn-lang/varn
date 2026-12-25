use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;
use vn_types::value::MapKey;
use vn_types::vm_value::KIND_HEAP;
use vn_types::NativeCtx;

fn cell(payload: u64) -> VmValue {
    VmValue::from_raw_parts(KIND_HEAP, payload)
}

#[inline(always)]
fn key_of(ctx: &ExecCtx, tag: u64, payload: u64) -> Option<MapKey> {
    let key = VmValue::from_raw_parts(tag, payload);
    if key.is_heap() || key.is_f64() {
        return ctx.find_map_key(key);
    }
    Some(MapKey(key))
}

#[vn_macros::jit_slow(field = "map_get")]
pub(crate) unsafe extern "C" fn jit_map_get(
    ctx: *mut ExecCtx,
    map: u64,
    key_tag: u64,
    key_payload: u64,
) {
    let ctx = unsafe { &mut *ctx };
    let mut found = VmValue::null();
    if let Some(map) = ctx.as_map(cell(map))
        && let Some(key) = key_of(ctx, key_tag, key_payload)
        && let Some(value) = map.read().get(&key)
    {
        found = *value;
    }
    ctx.jit.native_result = found;
}

#[vn_macros::jit_slow(field = "map_has")]
pub(crate) unsafe extern "C" fn jit_map_has(
    ctx: *mut ExecCtx,
    map: u64,
    key_tag: u64,
    key_payload: u64,
) -> u64 {
    let ctx = unsafe { &*ctx };
    let Some(map) = ctx.as_map(cell(map)) else {
        return 0;
    };
    let Some(key) = key_of(ctx, key_tag, key_payload) else {
        return 0;
    };
    u64::from(map.read().contains_key(&key))
}

#[vn_macros::jit_slow(field = "set_has")]
pub(crate) unsafe extern "C" fn jit_set_has(
    ctx: *mut ExecCtx,
    set: u64,
    key_tag: u64,
    key_payload: u64,
) -> u64 {
    let ctx = unsafe { &*ctx };
    let Some(set) = ctx.as_set(cell(set)) else {
        return 0;
    };
    let Some(key) = key_of(ctx, key_tag, key_payload) else {
        return 0;
    };
    u64::from(set.read().contains(&key))
}

#[vn_macros::jit_slow(field = "array_index_of")]
pub(crate) unsafe extern "C" fn jit_array_index_of(
    ctx: *mut ExecCtx,
    array: u64,
    item_tag: u64,
    item_payload: u64,
) -> i64 {
    let heap = unsafe { &(*ctx).heap };
    let item = VmValue::from_raw_parts(item_tag, item_payload);
    crate::heap_array::array_index_of(heap, cell(array), item, false).map_or(-1, |at| at as i64)
}
