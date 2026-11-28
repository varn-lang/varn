use crate::closure::VmClosure;
use crate::error::VmResult;
use crate::exec::ctx::ExecCtx;
use crate::exec::method_args::{MethodArgs, MethodOutcome};
use crate::value::VmValue;

impl ExecCtx {
    pub(crate) fn exec_call_method_reg(
        &mut self,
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
        match self.call_method(this_val, name_idx, cs, args, frame_idx, closure)? {
            MethodOutcome::Value(v) => {
                self.stack.unbox_into_reg(base, dest, v)?;
                Ok(false)
            }
            MethodOutcome::FramePushed => {
                self.frames.last_mut().expect("a pushed frame").return_reg = dest as u16;
                Ok(true)
            }
        }
    }

    pub(crate) fn exec_invoke_slot_reg(
        &mut self,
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
        match self.invoke_slot_slow(this_val, slot, cs, args, frame_idx, closure)? {
            MethodOutcome::Value(v) => {
                self.stack.unbox_into_reg(base, dest, v)?;
                Ok(false)
            }
            MethodOutcome::FramePushed => {
                self.frames.last_mut().expect("a pushed frame").return_reg = dest as u16;
                Ok(true)
            }
        }
    }

    pub(crate) fn exec_super_invoke_slot_reg(
        &mut self,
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
        match self.invoke_super_slot_slow(this_val, slot, args, frame_idx)? {
            MethodOutcome::Value(v) => {
                self.stack.unbox_into_reg(base, dest, v)?;
                Ok(false)
            }
            MethodOutcome::FramePushed => {
                self.frames.last_mut().expect("a pushed frame").return_reg = dest as u16;
                Ok(true)
            }
        }
    }
}
