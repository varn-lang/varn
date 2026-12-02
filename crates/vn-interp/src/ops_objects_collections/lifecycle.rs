use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

use super::ObjectFlow;
use crate::hi;
use crate::reg_ops::misc_ops::exec_assert_not_null as inner_assert_not_null;

#[inline(always)]
pub(crate) fn exec_assert_not_null(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let src = hi(w1);
    let v = cx.stack.box_reg(base, src);
    inner_assert_not_null(v)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_alloc_instance(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ObjectFlow> {
    let class = cx
        .stack
        .box_reg(base, hi(vn_vm::exec::fetch::peek_word(code, *ip)));
    *ip += 1;
    let instance = vn_vm::exec::class::op_alloc_instance(class, &mut cx.heap)?;
    cx.stack.unbox_into_reg(base, first_reg, instance)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_declare_layout(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    closure: &vn_vm::closure::VmClosure,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let layout_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let class = cx.stack.box_reg(base, hi(w1));
    let layout = vn_vm::exec::class::pool_layout(&closure.proto, layout_idx)?;
    vn_vm::exec::class::op_declare_layout(class, layout, &mut cx.heap)?;
    Ok(ObjectFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_freeze_class(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let class = cx.stack.box_reg(base, hi(w1));
    vn_vm::exec::class::op_freeze_class(class, &cx.heap)?;
    Ok(ObjectFlow::ContinueInstruction)
}
