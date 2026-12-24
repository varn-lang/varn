use crate::error::{RuntimeError, VmResult};
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;
use vn_types::PoolEntry;

#[cold]
fn undefined_enum() -> RuntimeError {
    RuntimeError::type_error("the enum of this variant is not defined yet")
}

impl ExecCtx {
    pub fn new_variant_from_regs(
        &mut self,
        base: usize,
        template: usize,
        start: usize,
        count: usize,
    ) -> VmResult<VmValue> {
        let template = self.stack.box_reg(base, template);
        let payload = (0..count).map(|k| self.stack.box_reg(base, start + k));
        self.heap
            .variant_from(template, payload)
            .ok_or_else(undefined_enum)
    }

    pub(crate) fn new_variant(
        &mut self,
        template: VmValue,
        payload: impl Iterator<Item = VmValue>,
    ) -> VmResult<VmValue> {
        self.heap
            .variant_from(template, payload)
            .ok_or_else(undefined_enum)
    }

    pub fn make_enum_variant(
        &mut self,
        constants: &[PoolEntry],
        def_idx: usize,
        class: VmValue,
    ) -> VmResult<VmValue> {
        let Some(PoolEntry::Variant(def)) = constants.get(def_idx) else {
            return Err(RuntimeError::new(
                "MakeEnumVariant: constant is not a variant",
            ));
        };
        let class_id = match class
            .is_heap()
            .then(|| self.heap.get(class.as_heap()))
            .flatten()
        {
            Some(crate::heap::HeapObj::Class(cls)) => cls.id,
            _ => {
                return Err(RuntimeError::new(
                    "MakeEnumVariant: the operand is not a class",
                ))
            }
        };
        let blank = vec![VmValue::null(); def.fields.len()];
        Ok(self.heap.define_variant(class_id, def, &blank))
    }
}
