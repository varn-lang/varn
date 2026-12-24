use crate::error::{RuntimeError, VmResult};
use crate::exec::core_export::StepVariants;
use crate::exec::ExecCtx;
use crate::value::VmValue;
use vn_core::CoreSum;

impl ExecCtx {
    pub(crate) fn step_of(&mut self, item: Option<VmValue>) -> VmResult<VmValue> {
        let variants = self.step_variants(item)?;
        let Some(value) = item else {
            return Ok(variants.done);
        };
        self.heap
            .variant_from(variants.item, std::iter::once(value))
            .ok_or_else(|| RuntimeError::new("a step template is not an enum variant"))
    }

    fn step_variants(&mut self, held: Option<VmValue>) -> VmResult<StepVariants> {
        if let Some(variants) = self.core_cache.step {
            return Ok(variants);
        }
        let sum = CoreSum::Step;
        let missing = || RuntimeError::new(format!("'{}' lacks a variant", sum.name()));
        let class = self.core_class(sum.module(), sum.name(), held)?;
        let done = class
            .get_static(sum.failure_variant())
            .ok_or_else(missing)?;
        let item = class
            .get_static(sum.success_variant())
            .ok_or_else(missing)?;
        let variants = StepVariants { done, item };
        self.core_cache.step = Some(variants);
        Ok(variants)
    }
}
