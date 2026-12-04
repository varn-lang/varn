use crate::error::RuntimeError;
use crate::exec::VmSuspend;
use crate::value::VmValue;
use crate::Vm;
use std::rc::Rc;

impl Vm {
    pub fn drive(&mut self, main: &Rc<vn_types::FunctionProto>) -> Result<VmValue, RuntimeError> {
        loop {
            let value = self.run(main.clone())?;
            match self.ctx.vm_suspend.take() {
                None => {
                    self.finish_tasks()?;
                    return Ok(value);
                }
                Some(VmSuspend::Await { cell, dest_reg }) => match self.ctx.settle_awaited(&cell) {
                    Ok(resolved) => self.ctx.resolve_awaiter(dest_reg, resolved),
                    Err(thrown) => self.ctx.reject_awaiter(thrown),
                },
                Some(VmSuspend::Yield { .. }) => {}
            }
        }
    }
}
