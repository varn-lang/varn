use crate::error::RuntimeError;
use crate::exec::VmSuspend;
use crate::value::VmValue;
use crate::Vm;
use std::rc::Rc;

pub enum BreakAction {
    Resume,
    Halt,
}

pub enum DriveResult {
    Done(VmValue),
    Stopped,
    Failed(RuntimeError),
}

impl Vm {
    pub fn drive(
        &mut self,
        main: &Rc<vn_types::FunctionProto>,
        on_break: &mut dyn FnMut(&mut Vm) -> BreakAction,
    ) -> DriveResult {
        loop {
            match self.run(main.clone()) {
                Ok(v) => match self.ctx.vm_suspend.take() {
                    None => return DriveResult::Done(v),
                    Some(VmSuspend::Await { cell, dest_reg }) => {
                        match self.ctx.settle_awaited(&cell) {
                            Ok(resolved) => self.ctx.resolve_awaiter(dest_reg, resolved),
                            Err(thrown) => self.ctx.reject_awaiter(thrown),
                        }
                    }
                    Some(VmSuspend::Yield { .. }) => {}
                    Some(VmSuspend::DebugBreak) => match on_break(self) {
                        BreakAction::Resume => {}
                        BreakAction::Halt => return DriveResult::Stopped,
                    },
                },
                Err(e) => return DriveResult::Failed(e),
            }
        }
    }
}
