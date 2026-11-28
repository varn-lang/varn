use vn_vm::closure::VmClosure;
use vn_vm::error::{RuntimeError, VmResult};
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;

#[inline(always)]
pub(crate) fn exec_get_fixed_field(
    cx: &mut ExecCtx,
    obj: VmValue,
    slot: usize,
    offset: u16,
    tag: u8,
) -> VmResult<VmValue> {
    if let vn_core::FieldAccess::Compact(kind) = vn_core::FieldAccess::decode(tag)
        && let Ok(v) = vn_vm::exec::props::get_fixed_field_at(obj, offset as u32, kind, &cx.heap)
    {
        return Ok(v);
    }

    vn_vm::exec::props::get_fixed_field(obj, slot, &mut cx.heap)
}

#[inline(always)]
pub(crate) fn exec_set_fixed_field(
    cx: &mut ExecCtx,
    obj: VmValue,
    slot: usize,
    offset: u16,
    tag: u8,
    val: VmValue,
) -> VmResult<()> {
    if let vn_core::FieldAccess::Compact(kind) = vn_core::FieldAccess::decode(tag)
        && vn_vm::exec::props::set_fixed_field_at(obj, offset as u32, kind, val, &mut cx.heap)
            .is_ok()
    {
        return Ok(());
    }
    vn_vm::exec::props::set_fixed_field(obj, slot, val, &mut cx.heap)
}

pub(crate) fn exec_get_super_reg(
    cx: &mut ExecCtx,
    this_val: VmValue,
    name_idx: usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> VmResult<VmValue> {
    let name_nv = closure.constants[name_idx];
    let name = cx
        .heap
        .str_val(name_nv)
        .ok_or_else(|| RuntimeError::new("GetSuper: non-string const"))?;

    let receiver = vn_vm::exec::props::get_class(this_val, &cx.heap);
    let cls = vn_vm::exec::class::home_class(receiver.clone(), closure, &cx.heap)
        .or_else(|| cx.frames[frame_idx].current_class.clone())
        .or(receiver)
        .ok_or_else(|| RuntimeError::new("GetSuper: 'this' has no class"))?;
    vn_vm::exec::class::op_get_super(cls, &name, this_val, &mut cx.heap)
}

pub(crate) fn exec_get_super_slot_reg(
    cx: &mut ExecCtx,
    this_val: VmValue,
    slot: usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> VmResult<VmValue> {
    let receiver = vn_vm::exec::props::get_class(this_val, &cx.heap);
    let cls = vn_vm::exec::class::home_class(receiver.clone(), closure, &cx.heap)
        .or_else(|| cx.frames[frame_idx].current_class.clone())
        .or(receiver)
        .ok_or_else(|| RuntimeError::new("GetSuperSlot: 'this' has no class"))?;
    vn_vm::exec::class::op_get_super_slot(cls, slot, this_val, &mut cx.heap)
}

pub(crate) fn exec_assert_not_null(v: VmValue) -> VmResult<()> {
    vn_vm::exec::advanced::assert_not_null(v)
}

pub(crate) fn exec_get_index(cx: &mut ExecCtx, obj: VmValue, key_nv: VmValue) -> VmResult<VmValue> {
    let key_nv = cx.canonical_key(key_nv);
    vn_vm::exec::collections::get_index(obj, key_nv, &mut cx.heap)
}

#[inline(always)]
pub(crate) fn exec_array_get_index(
    cx: &mut ExecCtx,
    obj: VmValue,
    key_nv: VmValue,
) -> VmResult<VmValue> {
    vn_vm::exec::collections::array_get_index(obj, key_nv, &mut cx.heap)
}

#[inline(always)]
pub(crate) fn exec_bytes_get_index(
    cx: &mut ExecCtx,
    obj: VmValue,
    key_nv: VmValue,
) -> VmResult<VmValue> {
    vn_vm::exec::collections::bytes_get_index(obj, key_nv, &mut cx.heap)
}

pub(crate) fn exec_set_index(
    cx: &mut ExecCtx,
    obj: VmValue,
    idx: VmValue,
    val: VmValue,
) -> VmResult<()> {
    let idx = cx.canonical_key(idx);
    vn_vm::exec::collections::set_index(obj, idx, val, &mut cx.heap)
}

#[inline(always)]
pub(crate) fn exec_array_set_index(
    cx: &mut ExecCtx,
    obj: VmValue,
    idx: VmValue,
    val: VmValue,
) -> VmResult<()> {
    vn_vm::exec::collections::array_set_index(obj, idx, val, &mut cx.heap)
}

#[inline(always)]
pub(crate) fn exec_bytes_set_index(
    cx: &mut ExecCtx,
    obj: VmValue,
    idx: VmValue,
    val: VmValue,
) -> VmResult<()> {
    vn_vm::exec::collections::bytes_set_index(obj, idx, val, &mut cx.heap)
}

#[inline(always)]
pub(crate) fn exec_map_get_index(
    cx: &mut ExecCtx,
    obj: VmValue,
    key_nv: VmValue,
) -> VmResult<VmValue> {
    let key_nv = cx.canonical_key(key_nv);
    vn_vm::exec::collections::map_get_index(obj, key_nv, &mut cx.heap)
}

#[inline(always)]
pub(crate) fn exec_map_set_index(
    cx: &mut ExecCtx,
    obj: VmValue,
    idx: VmValue,
    val: VmValue,
) -> VmResult<()> {
    let idx = cx.canonical_key(idx);
    vn_vm::exec::collections::map_set_index(obj, idx, val, &mut cx.heap)
}
