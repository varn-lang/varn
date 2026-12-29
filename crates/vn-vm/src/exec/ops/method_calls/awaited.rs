use super::slot::{slot_method, slot_out_of_range};
use crate::closure::VmClosure;
use crate::error::{RuntimeError, VmResult};
use crate::exec::ctx::ExecCtx;
use crate::exec::ctx_tasks::AwaitStep;
use crate::exec::host::isolates::Invoked;
use crate::exec::method_args::{MethodArgs, MethodOutcome};
use crate::exec::ops::interface::InterfaceMember;
use crate::value::VmValue;
use std::rc::Rc;
use vn_core::layout::MemberSlot;
use vn_types::value::ClassObj;

fn enters_directly(closure: &VmClosure) -> bool {
    let proto = &closure.proto;
    proto.is_async && !proto.is_generator && !proto.has_rest()
}

impl ExecCtx {
    pub(crate) fn await_call(&mut self, window: &[VmValue], dest: u16) -> VmResult<AwaitStep> {
        let callee = window[0];
        if let Some(closure) = self.awaitable_closure(callee) {
            return self.enter_awaited(closure, None, window, dest);
        }
        let value = match self.invoke_pushing(callee, window)? {
            Invoked::Value(v) => v,
            Invoked::Pushed(depth) => self.run_until(depth)?,
        };
        self.begin_await(value, dest)
    }

    pub(crate) fn await_slot(
        &mut self,
        slot: usize,
        window: &[VmValue],
        dest: u16,
    ) -> VmResult<AwaitStep> {
        let receiver = window[0];
        let class = crate::exec::props::get_class(receiver, &self.heap)
            .ok_or_else(|| RuntimeError::new("InvokeSlot: value has no class"))?;
        let (method, owner) =
            slot_method(&class, slot).ok_or_else(|| slot_out_of_range(&class, slot))?;
        if let Some(closure) = self.awaitable_closure(method) {
            return self.enter_awaited(closure, owner, window, dest);
        }
        let depth = self.frames.len();
        let args = MethodArgs::Boxed(&window[1..]);
        let outcome = self.dispatch_slot_method(method, owner, receiver, args, depth - 1)?;
        self.await_outcome(outcome, depth, dest)
    }

    pub(crate) fn await_interface(
        &mut self,
        selector: u32,
        window: &[VmValue],
        dest: u16,
    ) -> VmResult<AwaitStep> {
        let receiver = window[0];
        match self.interface_member(receiver, selector)? {
            InterfaceMember::Instance(MemberSlot::Method(slot)) => {
                self.await_slot(slot as usize, window, dest)
            }
            InterfaceMember::Instance(_)
            | InterfaceMember::Static(_)
            | InterfaceMember::Core(_) => {
                let depth = self.frames.len();
                let callee = self.interface_get(receiver, selector)?;
                let args = MethodArgs::Boxed(&window[1..]);
                let outcome = self.finish_generic_method_call(callee, receiver, args, depth - 1)?;
                self.await_outcome(outcome, depth, dest)
            }
        }
    }

    #[inline(always)]
    pub(crate) fn awaitable_closure(&self, callee: VmValue) -> Option<Rc<VmClosure>> {
        self.heap
            .closure_of(callee)
            .filter(|closure| enters_directly(closure))
            .cloned()
    }

    fn enter_awaited(
        &mut self,
        closure: Rc<VmClosure>,
        owner: Option<Rc<ClassObj>>,
        window: &[VmValue],
        dest: u16,
    ) -> VmResult<AwaitStep> {
        if self.call_depth() >= crate::frame::MAX_CALL_DEPTH {
            return Err(crate::frame::call_depth_exceeded());
        }
        crate::exec::scheduler::mount_call(self, closure, owner, window, dest);
        Ok(AwaitStep::Entered)
    }

    fn await_outcome(
        &mut self,
        outcome: MethodOutcome,
        depth: usize,
        dest: u16,
    ) -> VmResult<AwaitStep> {
        let value = match outcome {
            MethodOutcome::Value(v) => v,
            MethodOutcome::FramePushed => self.run_until(depth)?,
        };
        self.begin_await(value, dest)
    }
}
