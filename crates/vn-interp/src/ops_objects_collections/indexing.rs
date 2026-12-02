use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

use super::ObjectFlow;
use crate::hi;
use crate::lo;
use crate::reg_ops::misc_ops::exec_array_get_index as inner_array_get_index;
use crate::reg_ops::misc_ops::exec_array_set_index as inner_array_set_index;
use crate::reg_ops::misc_ops::exec_bytes_get_index as inner_bytes_get_index;
use crate::reg_ops::misc_ops::exec_bytes_set_index as inner_bytes_set_index;
use crate::reg_ops::misc_ops::exec_get_index as inner_get_index;
use crate::reg_ops::misc_ops::exec_map_get_index as inner_map_get_index;
use crate::reg_ops::misc_ops::exec_map_set_index as inner_map_set_index;
use crate::reg_ops::misc_ops::exec_set_index as inner_set_index;

#[inline(always)]
pub(crate) fn exec_get_index(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, hi(w1));
    let key_nv = cx.stack.box_reg(base, lo(w1));
    let result = inner_get_index(cx, obj, key_nv)?;
    cx.stack.unbox_into_reg(base, first_reg, result)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_array_get_index(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, hi(w1));
    let key_nv = cx.stack.box_reg(base, lo(w1));
    let result = inner_array_get_index(cx, obj, key_nv)?;
    cx.stack.unbox_into_reg(base, first_reg, result)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_bytes_get_index(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, hi(w1));
    let key_nv = cx.stack.box_reg(base, lo(w1));
    let result = inner_bytes_get_index(cx, obj, key_nv)?;
    cx.stack.unbox_into_reg(base, first_reg, result)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_map_get_index(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, hi(w1));
    let key_nv = cx.stack.box_reg(base, lo(w1));
    let result = inner_map_get_index(cx, obj, key_nv)?;
    cx.stack.unbox_into_reg(base, first_reg, result)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_set_index(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, first_reg);
    let idx = cx.stack.box_reg(base, hi(w1));
    let val = cx.stack.box_reg(base, lo(w1));
    inner_set_index(cx, obj, idx, val)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_array_set_index(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, first_reg);
    let idx = cx.stack.box_reg(base, hi(w1));
    let val = cx.stack.box_reg(base, lo(w1));
    inner_array_set_index(cx, obj, idx, val)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_bytes_set_index(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, first_reg);
    let idx = cx.stack.box_reg(base, hi(w1));
    let val = cx.stack.box_reg(base, lo(w1));
    inner_bytes_set_index(cx, obj, idx, val)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_map_set_index(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let obj = cx.stack.box_reg(base, first_reg);
    let idx = cx.stack.box_reg(base, hi(w1));
    let val = cx.stack.box_reg(base, lo(w1));
    inner_map_set_index(cx, obj, idx, val)?;
    Ok(ObjectFlow::ContinueInstruction)
}
