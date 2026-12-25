use super::*;

impl ExecCtx {
    pub(super) fn host_call_vm(
        &mut self,
        callee: VmValue,
        args: &[VmValue],
    ) -> Result<VmValue, vn_types::NativeError> {
        if crate::exec::contract::has_contract(self, callee) {
            crate::exec::contract::verify_call(self, callee, args)?;
        }
        self.host_call_vm_verified(callee, args)
    }

    #[inline(always)]
    pub(super) fn host_call_vm_verified(
        &mut self,
        callee: VmValue,
        args: &[VmValue],
    ) -> Result<VmValue, vn_types::NativeError> {
        if let Some(result) = self.call_compiled_direct(callee, args) {
            return Ok(result?);
        }
        let mut window = Vec::with_capacity(args.len() + 1);
        window.push(callee);
        window.extend_from_slice(args);
        Ok(self.invoke(callee, &window)?)
    }

    pub(super) fn host_task_from_host(
        &mut self,
        promise: vn_types::HostPromise,
        open: vn_types::HostOpen,
    ) -> VmValue {
        let cell = crate::task::TaskCell::host(promise.clone(), open);
        let handle = crate::task::alloc_handle(&mut self.heap, std::rc::Rc::clone(&cell));
        crate::exec::scheduler::adopt_host(cell, &promise);
        handle
    }

    pub(super) fn host_task_cancel(&mut self, task: VmValue) -> Result<(), String> {
        let cell = self
            .task_cell(task)
            .ok_or_else(|| "cancel: expected a task handle".to_string())?;
        crate::task::cancel(self, &cell);
        Ok(())
    }
}
