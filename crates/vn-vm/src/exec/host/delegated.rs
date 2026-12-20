use super::*;

impl ExecCtx {
    pub(super) fn host_write_stdout(&mut self, text: &str) -> std::io::Result<()> {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        out.write_all(text.as_bytes())?;
        out.flush()
    }

    pub(super) fn host_collection_write_barrier(&mut self, parent: VmValue, child: VmValue) {
        if parent.is_heap() {
            self.heap.write_barrier(parent.as_heap(), child);
        }
    }

    pub(super) fn host_is_array(&self, v: VmValue) -> bool {
        v.is_heap()
            && matches!(
                self.heap.get(v.as_heap()),
                Some(HeapObj::Array(_) | HeapObj::Tuple(_))
            )
    }

    pub(super) fn host_array_repack(&mut self, arr: VmValue, storage: vn_core::ArrayStorage) {
        if arr.is_heap()
            && let Some(HeapObj::Array(array)) = self.heap.get(arr.as_heap())
        {
            array.repack(storage);
        }
    }

    pub(super) fn host_enum_variant_name(&self, value: VmValue) -> Option<std::sync::Arc<str>> {
        self.heap
            .enum_view(value)
            .map(|view| view.def.variant_name.clone())
    }

    pub(super) fn host_user_to_string(&mut self, value: VmValue) -> Option<VmValue> {
        let class = crate::exec::props::get_class(value, &self.heap)?;
        let declared = class.find_method("toString")?;
        self.heap.closure_of(declared)?;
        self.bound_method(value, "toString")
    }

    pub(super) fn host_alloc_instance_of(&mut self, class_id: u32) -> Option<VmValue> {
        let class = ClassObj::find_by_id(class_id)?;
        let instance = std::ops::DerefMut::deref_mut(&mut self.heap)
            .alloc_instance(&class)
            .0;
        Some(VmValue::from_heap(instance))
    }

    pub(super) fn host_find_class_id(&mut self, module: &str, name: &str) -> Option<u32> {
        let id = self.heap.class_home_id(module, name);
        if ClassObj::find_by_id(id).is_none() {
            self.load_module(module).ok()?;
        }
        ClassObj::find_by_id(self.heap.class_home_id(module, name)).map(|class| class.id)
    }

    pub(super) fn host_resume_generator(
        &mut self,
        generator: VmValue,
        closing: bool,
    ) -> vn_types::NativeFnResult {
        let state = self
            .heap
            .generator_of(generator)
            .ok_or_else(|| vn_types::NativeError::type_error("generator.next: invalid receiver"))?;
        if state.is_async {
            return Ok(self.step_generator_task(&state));
        }
        self.resume_generator(&state, VmValue::from_bool(closing))
            .map_err(vn_types::NativeError::from)
    }

    pub(super) fn host_close_async_generator(&mut self, generator: VmValue) -> VmValue {
        let Some(state) = self.heap.generator_of(generator) else {
            return self.host_task_resolved(VmValue::null());
        };
        if !state.is_suspended() {
            state.close();
            return self.host_task_resolved(VmValue::null());
        }
        state.begin_close();
        self.step_generator_task(&state)
    }

    pub(super) fn host_close_generator(
        &mut self,
        generator: VmValue,
    ) -> Result<(), vn_types::NativeError> {
        let Some(state) = self.heap.generator_of(generator) else {
            return Ok(());
        };
        self.close_generator_state(&state)
            .map_err(vn_types::NativeError::from)
    }

    pub(super) fn host_class_from_value(&self, value: VmValue) -> Option<std::rc::Rc<ClassObj>> {
        if !value.is_heap() {
            return None;
        }
        match self.heap.get(value.as_heap()) {
            Some(crate::heap::HeapObj::Class(cls)) => Some(cls.clone()),
            Some(_) | None => None,
        }
    }
}
