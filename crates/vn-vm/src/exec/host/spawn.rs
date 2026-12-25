use super::*;

impl ExecCtx {
    pub(super) fn host_task_resolved(&mut self, value: VmValue) -> VmValue {
        let cell = if value.is_null() {
            self.queue().nothing()
        } else {
            crate::task::TaskCell::settled(Ok(value))
        };
        crate::task::alloc_handle(&mut self.heap, cell)
    }
    pub(super) fn host_task_rejected(&mut self, value: VmValue) -> VmValue {
        let cell = crate::task::TaskCell::pending();
        crate::task::settle(self, &cell, Err(value));
        crate::task::alloc_handle(&mut self.heap, cell)
    }
    pub(super) fn host_spawn_isolate(
        &mut self,
        module_path: &str,
        export_name: &str,
        args: Vec<vn_types::value::SendValue>,
    ) -> Result<vn_types::HostPromise, String> {
        isolate_spawn::spawn_isolate(self, module_path, export_name, args)
    }
}
