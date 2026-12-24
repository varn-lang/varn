use crate::error::VmResult;
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

impl ExecCtx {
    pub(crate) fn enum_variant_template(&self, receiver: VmValue, name: &str) -> Option<VmValue> {
        if !receiver.is_heap() {
            return None;
        }
        let crate::heap::HeapObj::Class(cls) = self.heap.get(receiver.as_heap())? else {
            return None;
        };
        let template = cls.get_static(name)?;
        self.heap.enum_view(template).map(|_| template)
    }

    pub(crate) fn construct_enum_variant(
        &mut self,
        template: VmValue,
        args: crate::exec::method_args::MethodArgs<'_>,
    ) -> Option<VmValue> {
        let values: Vec<VmValue> = (0..args.len()).map(|i| args.get(&self.stack, i)).collect();
        self.heap.variant_from(template, &values)
    }

    pub fn exec_spawn(&mut self, task_val: VmValue) -> VmResult<VmValue> {
        Ok(task_val)
    }
}
