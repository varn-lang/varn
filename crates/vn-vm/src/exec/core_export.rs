use crate::error::{RuntimeError, VmResult};
use crate::exec::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;

impl ExecCtx {
    pub(crate) fn core_export(
        &mut self,
        module: &str,
        name: &str,
        held: Option<VmValue>,
    ) -> VmResult<VmValue> {
        let held = held.filter(|value| value.is_heap());
        let scope = self.heap.cells.pin(held.map(|value| value.as_heap()));
        let loaded = self.load_module(module);
        self.heap.cells.exit_native(scope);
        let loaded = loaded?;
        match self.heap.get(loaded.as_heap()) {
            Some(HeapObj::Module(exports)) => exports
                .export_map
                .get(name)
                .and_then(|&slot| exports.exports.get(slot))
                .copied(),
            _ => None,
        }
        .ok_or_else(|| RuntimeError::new(format!("'{name}' is not exported by {module}")))
    }
}
