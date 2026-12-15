use crate::error::VmResult;
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

impl ExecCtx {
    pub(crate) fn enum_variant_template(
        &self,
        receiver: VmValue,
        name: &str,
    ) -> Option<vn_types::value::EnumVariantData> {
        if !receiver.is_heap() {
            return None;
        }
        let crate::heap::HeapObj::Class(cls) = self.heap.get(receiver.as_heap())? else {
            return None;
        };
        let template = cls.statics.borrow().get(name).copied()?;
        let view = self.heap.enum_view(template)?;
        Some(vn_types::value::EnumVariantData {
            enum_class_id: view.class_id,
            def: std::sync::Arc::clone(view.def),
            slots: view.slots.to_vec(),
        })
    }

    pub(crate) fn construct_enum_variant(
        &mut self,
        template: &vn_types::value::EnumVariantData,
        args: crate::exec::method_args::MethodArgs<'_>,
    ) -> Option<VmValue> {
        let arg_count = args.len();
        if template.def.fields.is_empty() && arg_count == 0 {
            return None;
        }
        let values: Vec<VmValue> = (0..arg_count).map(|i| args.get(&self.stack, i)).collect();
        let instance = template.instantiate(&values);
        Some(VmValue::from_heap(self.heap.alloc(
            crate::heap::HeapObj::EnumVariant(Box::new(instance)),
        )))
    }

    pub fn exec_spawn(&mut self, task_val: VmValue) -> VmResult<VmValue> {
        Ok(task_val)
    }
}
