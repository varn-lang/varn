use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::exec::method_args::{MethodArgs, MethodOutcome};
use vn_vm::value::VmValue;

pub(crate) fn exec_call_method_reg(
    cx: &mut ExecCtx,
    this_val: VmValue,
    base: usize,
    name_idx: usize,
    cs: usize,
    arg_start: usize,
    arg_count: usize,
    dest: usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> VmResult<bool> {
    let args = MethodArgs::Regs {
        base,
        start: arg_start,
        count: arg_count,
    };
    match cx.call_method(this_val, name_idx, cs, args, frame_idx, closure)? {
        MethodOutcome::Value(v) => {
            cx.stack.unbox_into_reg(base, dest, v)?;
            Ok(false)
        }
        MethodOutcome::FramePushed => {
            cx.frames.last_mut().expect("a pushed frame").return_reg = dest as u16;
            Ok(true)
        }
    }
}

pub(crate) fn exec_invoke_slot_reg(
    cx: &mut ExecCtx,
    this_val: VmValue,
    slot: usize,
    base: usize,
    cs: usize,
    arg_start: usize,
    arg_count: usize,
    dest: usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> VmResult<bool> {
    let args = MethodArgs::Regs {
        base,
        start: arg_start,
        count: arg_count,
    };
    match cx.invoke_slot_slow(this_val, slot, cs, args, frame_idx, closure)? {
        MethodOutcome::Value(v) => {
            cx.stack.unbox_into_reg(base, dest, v)?;
            Ok(false)
        }
        MethodOutcome::FramePushed => {
            cx.frames.last_mut().expect("a pushed frame").return_reg = dest as u16;
            Ok(true)
        }
    }
}

pub(crate) fn exec_interface_invoke_reg(
    cx: &mut ExecCtx,
    this_val: VmValue,
    selector: u32,
    base: usize,
    cs: usize,
    arg_start: usize,
    arg_count: usize,
    dest: usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> VmResult<bool> {
    let args = MethodArgs::Regs {
        base,
        start: arg_start,
        count: arg_count,
    };
    match cx.invoke_interface_slow(this_val, selector, cs, args, frame_idx, closure)? {
        MethodOutcome::Value(v) => {
            cx.stack.unbox_into_reg(base, dest, v)?;
            Ok(false)
        }
        MethodOutcome::FramePushed => {
            cx.frames.last_mut().expect("a pushed frame").return_reg = dest as u16;
            Ok(true)
        }
    }
}

pub(crate) fn exec_super_invoke_slot_reg(
    cx: &mut ExecCtx,
    this_val: VmValue,
    slot: usize,
    base: usize,
    arg_start: usize,
    arg_count: usize,
    dest: usize,
    frame_idx: usize,
) -> VmResult<bool> {
    let args = MethodArgs::Regs {
        base,
        start: arg_start,
        count: arg_count,
    };
    match cx.invoke_super_slot_slow(this_val, slot, args, frame_idx)? {
        MethodOutcome::Value(v) => {
            cx.stack.unbox_into_reg(base, dest, v)?;
            Ok(false)
        }
        MethodOutcome::FramePushed => {
            cx.frames.last_mut().expect("a pushed frame").return_reg = dest as u16;
            Ok(true)
        }
    }
}
