use crate::error::{RuntimeError, VmResult};
use crate::exec::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use vn_core::CoreSum;

impl ExecCtx {
    pub(crate) fn step_of(&mut self, item: Option<VmValue>) -> VmResult<VmValue> {
        let sum = CoreSum::Step;
        let missing = || RuntimeError::new(format!("'{}' lacks a variant", sum.name()));
        let class = self.core_export(sum.module(), sum.name(), item)?;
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
