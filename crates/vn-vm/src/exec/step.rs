use crate::error::{RuntimeError, VmResult};
use crate::exec::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use vn_core::CoreSum;

impl ExecCtx {
    pub(crate) fn step_of(&mut self, item: Option<VmValue>) -> VmResult<VmValue> {
        let sum = CoreSum::Step;
        let missing = || RuntimeError::new(format!("'{}' is not exported", sum.name()));
        let pinned = item
            .filter(|value| value.is_heap())
            .map(|value| value.as_heap());
        let scope = self.heap.cells.pin(pinned);
        let module = self.load_module(sum.module());
        self.heap.cells.exit_native(scope);
        let module = module?;
        let class = match self.heap.get(module.as_heap()) {
            Some(HeapObj::Module(loaded)) => loaded
                .export_map
                .get(sum.name())
                .and_then(|&slot| loaded.exports.get(slot))
                .copied()
                .ok_or_else(missing)?,
            _ => return Err(missing()),
        };
        let Some(value) = item else {
            let Some(HeapObj::Class(class)) = self.heap.get(class.as_heap()) else {
                return Err(missing());
            };
            return class.get_static(sum.failure_variant()).ok_or_else(missing);
        };
        let template = self
            .enum_variant_template(class, sum.success_variant())
            .ok_or_else(missing)?;
        let instance = template.instantiate(&[value]);
        Ok(VmValue::from_heap(
            self.heap.alloc(HeapObj::EnumVariant(Box::new(instance))),
        ))
    }
}
