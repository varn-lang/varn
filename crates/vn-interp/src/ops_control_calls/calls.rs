use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

use super::ControlCallFlow;
use crate::hi;
use crate::lo;
use crate::reg_ops::call_spread::exec_call_spread_reg;
use crate::reg_ops::calls::exec_call_reg;
use crate::reg_ops::method_call_ops::exec_call_method_reg;
use crate::reg_ops::method_call_ops::exec_invoke_slot_reg;
use crate::reg_ops::method_call_ops::exec_super_invoke_slot_reg;

#[inline(always)]
pub(crate) fn exec_call(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
) -> VmResult<ControlCallFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let w2 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (dest, callee_reg) = (hi(w1), lo(w1));
    let (arg_count, arg_start) = (hi(w2), lo(w2));
    cx.frames[frame_idx].ip = *ip;
    let callee = cx.stack.box_reg(base, callee_reg);
    let jumped = exec_call_reg(cx, callee, base, arg_start, arg_count, dest, frame_idx)?;
    if jumped {
        return Ok(ControlCallFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_call_self(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
) -> VmResult<ControlCallFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let w2 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (dest, _) = (hi(w1), lo(w1));
    let (arg_count, arg_start) = (hi(w2), lo(w2));
    cx.frames[frame_idx].ip = *ip;
    let jumped =
        crate::reg_ops::calls::exec_call_self(cx, base, arg_start, arg_count, dest, frame_idx)?;
    if jumped {
        return Ok(ControlCallFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_call_method(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ControlCallFlow> {
    let cs = first_reg;
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let w3 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (dest, obj_reg) = (hi(w1), lo(w1));
    let (arg_count, arg_start) = (hi(w3), lo(w3));
    cx.frames[frame_idx].ip = *ip;
    let this_val = cx.stack.box_reg(base, obj_reg);
    let jumped = exec_call_method_reg(
        cx, this_val, base, name_idx, cs, arg_start, arg_count, dest, frame_idx, closure,
    )?;
    if jumped {
        return Ok(ControlCallFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_invoke_virtual(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ControlCallFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let w3 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (dest, this_reg) = (hi(w1), lo(w1));
    let (arg_count, arg_start) = (hi(w3), lo(w3));
    cx.frames[frame_idx].ip = *ip;
    let this_val = cx.stack.box_reg(base, this_reg);
    let jumped = exec_call_method_reg(
        cx, this_val, base, name_idx, first_reg, arg_start, arg_count, dest, frame_idx, closure,
    )?;
    if jumped {
        return Ok(ControlCallFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_invoke_slot(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ControlCallFlow> {
    let cs = first_reg;
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let w3 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (dest, recv_reg) = (hi(w1), lo(w1));
    let (arg_count, arg_start) = (hi(w3), lo(w3));
    cx.frames[frame_idx].ip = *ip;
    let this_val = cx.stack.box_reg(base, recv_reg);
    let jumped = exec_invoke_slot_reg(
        cx, this_val, slot, base, cs, arg_start, arg_count, dest, frame_idx, closure,
    )?;
    if jumped {
        return Ok(ControlCallFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_interface_invoke(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<ControlCallFlow> {
    let cs = first_reg;
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let selector = crate::ops_objects_collections::props::fetch_selector(code, ip);
    let w4 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (dest, recv_reg) = (hi(w1), lo(w1));
    let (arg_count, arg_start) = (hi(w4), lo(w4));
    cx.frames[frame_idx].ip = *ip;
    let this_val = cx.stack.box_reg(base, recv_reg);
    let jumped = crate::reg_ops::method_call_ops::exec_interface_invoke_reg(
        cx, this_val, selector, base, cs, arg_start, arg_count, dest, frame_idx, closure,
    )?;
    if jumped {
        return Ok(ControlCallFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_super_invoke_slot(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
) -> VmResult<ControlCallFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let w3 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (dest, _) = (hi(w1), lo(w1));
    let (arg_count, arg_start) = (hi(w3), lo(w3));
    cx.frames[frame_idx].ip = *ip;
    let this_val = cx.stack.box_reg(base, 0);
    let jumped = exec_super_invoke_slot_reg(
        cx, this_val, slot, base, arg_start, arg_count, dest, frame_idx,
    )?;
    if jumped {
        return Ok(ControlCallFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_call_spread(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
) -> VmResult<ControlCallFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let w2 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (dest, callee_reg) = (hi(w1), lo(w1));
    let (arg_count, arg_start) = (hi(w2), lo(w2));
    cx.frames[frame_idx].ip = *ip;
    let callee = cx.stack.box_reg(base, callee_reg);
    let jumped = exec_call_spread_reg(cx, callee, base, arg_start, arg_count, dest, frame_idx)?;
    if jumped {
        return Ok(ControlCallFlow::ContinueFrame);
    }
    let frame_idx2 = cx.frames.len() - 1;
    *ip = cx.frames[frame_idx2].ip;
    Ok(ControlCallFlow::ContinueInstruction)
}
