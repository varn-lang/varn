use crate::error::{RuntimeError, VmResult};
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;
use vn_types::PoolEntry;

impl ExecCtx {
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
        let mut data = vn_types::value::EnumVariantData::unit(def.clone());
        data.enum_class_id = Some(class_id);
        Ok(self.heap.alloc_enum_variant_vm(data))
    }
}
