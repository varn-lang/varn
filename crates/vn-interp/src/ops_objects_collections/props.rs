use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

use super::ObjectFlow;
use crate::hi;
use crate::lo;
use crate::reg_ops::get_property_reg::exec_get_property_reg;
use crate::reg_ops::misc_ops::exec_get_fixed_field as inner_get_fixed_field;
use crate::reg_ops::misc_ops::exec_get_super_reg as inner_get_super_reg;
use crate::reg_ops::misc_ops::exec_get_super_slot_reg as inner_get_super_slot_reg;
use crate::reg_ops::misc_ops::exec_set_fixed_field as inner_set_fixed_field;

#[inline(always)]
pub(crate) fn exec_get_property(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj_reg = hi(w1);
    let cs_idx = lo(w1);
    let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    cx.frames[frame_idx].ip = *ip;
    let obj = cx.stack.box_reg(base, obj_reg);
    let jumped = exec_get_property_reg(
        cx, obj, name_idx, cs_idx, first_reg, base, frame_idx, closure,
    )?;
    if jumped {
        return Ok(ObjectFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_get_slot_method(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj_reg = hi(w1);
    let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let obj = cx.stack.box_reg(base, obj_reg);
    let val = vn_vm::exec::method_bind::slot_method_bound(obj, slot, &mut cx.heap)?;
    cx.stack.unbox_into_reg(base, first_reg, val)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_get_property_maybe(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let obj_reg = hi(vn_vm::exec::fetch::peek_word(code, *ip));
    *ip += 1;
    let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let obj = cx.stack.box_reg(base, obj_reg);
    let name_nv = closure.constants[name_idx];
    let name = cx.heap.str_val(name_nv).unwrap_or_else(|| {
        closure.proto.chunk.constants[name_idx]
            .as_str()
            .unwrap_or("")
            .into()
    });
    let result = vn_vm::exec::props::get_property_maybe(obj, &name, &mut cx.heap);
    cx.stack.unbox_into_reg(base, first_reg, result)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_set_property(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let val_reg = hi(w1);
    let cs_idx = lo(w1);
    let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let obj_reg = first_reg;
    cx.frames[frame_idx].ip = *ip;
    let obj = cx.stack.box_reg(base, obj_reg);
    let val = cx.stack.box_reg(base, val_reg);
    let jumped = cx.exec_set_property_reg(obj, val, name_idx, cs_idx, base, frame_idx, closure)?;
    if jumped {
        return Ok(ObjectFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_get_fixed_field(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let obj_reg = hi(vn_vm::exec::fetch::peek_word(code, *ip));
    let tag = (vn_vm::exec::fetch::peek_word(code, *ip) & 0xFF) as u8;
    *ip += 1;
    let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let offset = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, obj_reg);
    let r = inner_get_fixed_field(cx, obj, slot, offset, tag)?;
    cx.stack.unbox_into_reg(base, first_reg, r)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_set_fixed_field(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let val_reg = hi(vn_vm::exec::fetch::peek_word(code, *ip));
    let tag = (vn_vm::exec::fetch::peek_word(code, *ip) & 0xFF) as u8;
    *ip += 1;
    let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let offset = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, first_reg);
    let val = cx.stack.box_reg(base, val_reg);
    inner_set_fixed_field(cx, obj, slot, offset, tag, val)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_interface_get(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (obj_reg, cs) = (hi(w1), lo(w1));
    let selector = fetch_selector(code, ip);
    cx.frames[frame_idx].ip = *ip;
    let obj = cx.stack.box_reg(base, obj_reg);
    let value = cx.interface_get_at(obj, selector, cs, closure)?;
    cx.stack.unbox_into_reg(base, first_reg, value)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_interface_set(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (val_reg, cs) = (hi(w1), lo(w1));
    let selector = fetch_selector(code, ip);
    cx.frames[frame_idx].ip = *ip;
    let obj = cx.stack.box_reg(base, first_reg);
    let val = cx.stack.box_reg(base, val_reg);
    cx.interface_set_at(obj, selector, val, cs, closure)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn fetch_selector(code: &[u16], ip: &mut usize) -> u32 {
    let high = vn_vm::exec::fetch::peek_word(code, *ip) as u32;
    *ip += 1;
    let low = vn_vm::exec::fetch::peek_word(code, *ip) as u32;
    *ip += 1;
    (high << 16) | low
}

#[inline(always)]
pub(crate) fn exec_get_super(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let this_val = cx.stack.box_reg(base, 0);
    cx.frames[frame_idx].ip = *ip;
    let val = inner_get_super_reg(cx, this_val, name_idx, frame_idx, closure)?;
    let frame_idx2 = cx.frames.len() - 1;
    cx.stack.unbox_into_reg(base, first_reg, val)?;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_get_super_slot(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let this_val = cx.stack.box_reg(base, 0);
    cx.frames[frame_idx].ip = *ip;
    let val = inner_get_super_slot_reg(cx, this_val, slot, frame_idx, closure)?;
    let frame_idx2 = cx.frames.len() - 1;
    cx.stack.unbox_into_reg(base, first_reg, val)?;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ObjectFlow::ContinueInstruction)
}
