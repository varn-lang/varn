use crate::error::{RuntimeError, VmResult};
use crate::exec::core_export::StepVariants;
use crate::exec::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use vn_core::CoreSum;

impl ExecCtx {
    pub(crate) fn step_of(&mut self, item: Option<VmValue>) -> VmResult<VmValue> {
        let variants = self.step_variants(item)?;
        let Some(value) = item else {
            return Ok(variants.done);
        };
        let instance = variants.item.instantiate(&[value]);
        Ok(VmValue::from_heap(
            self.heap.alloc(HeapObj::EnumVariant(Box::new(instance))),
        ))
    }

    fn step_variants(&mut self, held: Option<VmValue>) -> VmResult<StepVariants> {
        if let Some(variants) = &self.core_cache.step {
            return Ok(variants.clone());
        }
        let sum = CoreSum::Step;
        let missing = || RuntimeError::new(format!("'{}' lacks a variant", sum.name()));
        let class = self.core_class(sum.module(), sum.name(), held)?;
        let done = class
            .get_static(sum.failure_variant())
            .ok_or_else(missing)?;
        let template = class
            .get_static(sum.success_variant())
            .ok_or_else(missing)?;
        let view = self.heap.enum_view(template).ok_or_else(missing)?;
        let item = vn_types::value::EnumVariantData {
            enum_class_id: view.class_id,
            def: std::sync::Arc::clone(view.def),
            slots: view.slots.to_vec(),
        };
        let variants = StepVariants {
            done,
            item: std::rc::Rc::new(item),
        };
        self.core_cache.step = Some(variants.clone());
        Ok(variants)
    }
}
