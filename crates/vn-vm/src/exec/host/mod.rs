mod alloc;
mod buffers;
mod direct_call;
mod isolate_spawn;
pub(crate) mod isolates;
mod metadata;
mod objects;
mod sendable;
mod spawn;
mod strings;
mod tasks;

use super::ctx::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use vn_types::{ClassObj, NativeCtx, NativeFn, ResourceStore};

impl NativeCtx for ExecCtx {
    fn write_stdout(&mut self, text: &str) -> std::io::Result<()> {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        out.write_all(text.as_bytes())?;
        out.flush()
    }

    fn fs_root(&self) -> Option<&std::path::Path> {
        self.fs_root.as_deref()
    }

    fn alloc_str(&mut self, s: &str) -> VmValue {
        self.heap.alloc_str_dynamic(s)
    }

    fn map_key(&mut self, v: VmValue) -> Result<vn_types::value::MapKey, vn_types::NativeError> {
        self.host_map_key(v)
    }

    fn str_map_key(&mut self, s: &str) -> vn_types::value::MapKey {
        self.host_str_map_key(s)
    }

    fn sealed_element(&self, container: VmValue, position: usize, value: VmValue) -> VmValue {
        crate::exec::reified::sealed_element(&self.heap, container, position, value)
    }

    fn class_home_id(&mut self, module: &str, name: &str) -> u32 {
        self.heap.class_home_id(module, name)
    }

    fn collection_write_barrier(&mut self, parent: VmValue, child: VmValue) {
        if parent.is_heap() {
            self.heap.write_barrier(parent.as_heap(), child);
        }
    }

    fn alloc_str_owned(&mut self, s: String) -> VmValue {
        self.heap.alloc_str_dynamic(&s)
    }

    fn str_repr(&self, v: VmValue) -> String {
        self.heap.str_repr(v)
    }

    fn str_repr_borrowed<'a>(&'a self, v: VmValue) -> std::borrow::Cow<'a, str> {
        self.heap.str_repr_borrowed(v)
    }

    fn str_owned(&self, v: VmValue) -> Option<String> {
        self.host_str_owned(v)
    }

    fn str_shared(&self, v: VmValue) -> Option<std::sync::Arc<str>> {
        self.heap.str_shared(v)
    }

    fn str_shared_cached(&self, v: VmValue) -> Option<(std::sync::Arc<str>, bool)> {
        self.heap.str_shared_cached(v)
    }

    fn str_sub(&mut self, base: &vn_types::marshal::VnStr, start: usize, len: usize) -> VmValue {
        self.host_str_sub(base, start, len)
    }

    fn str_is_ascii(&self, v: VmValue) -> bool {
        self.heap.str_is_ascii(v)
    }

    fn boundary(&self) -> Option<&dyn vn_types::Boundary> {
        Some(self)
    }

    fn boundary_mut(&mut self) -> Option<&mut dyn vn_types::Boundary> {
        Some(self)
    }

    fn char_at(&self, text: VmValue, index: i64) -> VmValue {
        self.heap.char_at(text, index)
    }

    fn is_string(&self, v: VmValue) -> bool {
        v.is_sso() || (v.is_heap() && matches!(self.heap.get(v.as_heap()), Some(HeapObj::Str(_))))
    }

    fn is_array(&self, v: VmValue) -> bool {
        v.is_heap()
            && matches!(
                self.heap.get(v.as_heap()),
                Some(HeapObj::Array(_) | HeapObj::Tuple(_))
            )
    }

    fn is_tuple(&self, v: VmValue) -> bool {
        v.is_heap() && matches!(self.heap.get(v.as_heap()), Some(HeapObj::Tuple(_)))
    }

    fn alloc_array(&mut self, storage: vn_core::ArrayStorage, items: Vec<VmValue>) -> VmValue {
        self.heap.alloc_array_vm(storage, items)
    }

    fn alloc_array_filled(&mut self, len: usize, value: VmValue) -> VmValue {
        self.heap.alloc_array_filled_vm(len, value)
    }

    fn alloc_array_inferred(&mut self, items: Vec<VmValue>) -> VmValue {
        self.heap.alloc_array_inferred_vm(items)
    }

    fn alloc_tuple(&mut self, items: Vec<VmValue>) -> VmValue {
        self.heap.alloc_tuple_vm(items)
    }

    fn array_len(&self, arr: VmValue) -> usize {
        crate::heap_array::array_len(&self.heap, arr)
    }

    fn array_get(&self, arr: VmValue, idx: usize) -> Option<VmValue> {
        crate::heap_array::array_get(&self.heap, arr, idx)
    }

    fn array_repack(&mut self, arr: VmValue, storage: vn_core::ArrayStorage) {
        if arr.is_heap()
            && let Some(HeapObj::Array(array)) = self.heap.get(arr.as_heap())
        {
            array.repack(storage);
        }
    }

    fn array_set(&mut self, arr: VmValue, idx: usize, val: VmValue) {
        crate::heap_array::array_set(&mut self.heap, arr, idx, val)
    }

    fn array_find(
        &self,
        arr: VmValue,
        needle: VmValue,
        from_end: bool,
    ) -> vn_types::vm_value::Found {
        crate::heap_array::array_find(&self.heap, arr, needle, from_end)
    }

    fn array_fill_range(&mut self, arr: VmValue, value: VmValue, start: usize, end: usize) -> bool {
        crate::heap_array::array_fill_range(&self.heap, arr, value, start, end)
    }

    fn array_reserve(&mut self, arr: VmValue, additional: usize) {
        crate::heap_array::array_reserve(&self.heap, arr, additional)
    }

    fn array_sort_natural(&mut self, arr: VmValue) -> bool {
        crate::heap_array::array_sort_natural(&self.heap, arr)
    }

    fn array_reverse(&mut self, arr: VmValue) -> bool {
        crate::heap_array::array_reverse(&self.heap, arr)
    }

    fn array_slice(&mut self, arr: VmValue, start: usize, end: usize) -> Option<VmValue> {
        let repr = crate::heap_array::array_slice_repr(&self.heap, arr, start, end)?;
        Some(self.heap.alloc_array_repr(false, repr))
    }

    fn array_push(&mut self, arr: VmValue, val: VmValue) {
        crate::heap_array::array_push(&mut self.heap, arr, val)
    }

    fn array_pop(&mut self, arr: VmValue) -> Option<VmValue> {
        crate::heap_array::array_pop(&self.heap, arr)
    }

    fn values_equal(&self, a: VmValue, b: VmValue) -> bool {
        crate::exec::compare::eq(a, b, &self.heap)
    }

    fn same_value_zero(&self, a: VmValue, b: VmValue) -> bool {
        crate::exec::compare::same_value(a, b, &self.heap)
    }

    fn array_for_each(&self, arr: VmValue, f: &mut dyn FnMut(VmValue, usize)) {
        crate::heap_array::array_for_each(&self.heap, arr, f)
    }

    fn is_object(&self, v: VmValue) -> bool {
        self.host_is_object(v)
    }

    fn object_for_each(&self, obj: VmValue, f: &mut dyn FnMut(&str, VmValue)) {
        self.host_object_for_each(obj, f)
    }

    fn map_for_each(&self, map: VmValue, f: &mut dyn FnMut(VmValue, VmValue)) {
        self.host_map_for_each(map, f)
    }

    fn get_object_shape(&self, obj: VmValue) -> Option<std::rc::Rc<vn_types::Shape>> {
        self.host_get_object_shape(obj)
    }

    fn alloc_object(&mut self) -> VmValue {
        self.heap.alloc_object()
    }

    fn alloc_object_with_shape(
        &mut self,
        shape: &std::rc::Rc<vn_types::Shape>,
        values: Vec<VmValue>,
    ) -> VmValue {
        self.host_alloc_object_with_shape(shape, values)
    }

    fn get_field(&self, obj: VmValue, key: &str) -> Option<VmValue> {
        self.host_get_field(obj, key)
    }

    fn set_field(&mut self, obj: VmValue, key: &str, val: VmValue) {
        self.host_set_field(obj, key, val)
    }

    fn alloc_fn(&mut self, f: NativeFn, name: &'static str, mask: u64) -> VmValue {
        self.heap.alloc_native_fn(f, name, mask)
    }

    fn alloc_class(&mut self, class: std::rc::Rc<ClassObj>) -> VmValue {
        self.heap.alloc_class_vm(class)
    }

    fn enum_variant(
        &mut self,
        module: &'static str,
        enum_name: &'static str,
        variant: &'static str,
        payload: &[VmValue],
    ) -> Result<VmValue, String> {
        ExecCtx::enum_variant(self, module, enum_name, variant, payload).map_err(|e| e.to_string())
    }

    fn enum_variant_name(&self, value: VmValue) -> Option<std::sync::Arc<str>> {
        self.heap
            .enum_view(value)
            .map(|view| view.def.variant_name.clone())
    }

    fn alloc_range(&mut self, start: i64, end: i64, inclusive: bool) -> VmValue {
        self.heap.alloc_range(start, end, inclusive)
    }

    fn call_vm(
        &mut self,
        callee: VmValue,
        args: &[VmValue],
    ) -> Result<VmValue, vn_types::NativeError> {
        self.host_call_vm(callee, args)
    }

    fn call_vm_verified(
        &mut self,
        callee: VmValue,
        args: &[VmValue],
    ) -> Result<VmValue, vn_types::NativeError> {
        self.host_call_vm_verified(callee, args)
    }

    fn verify_callback(
        &mut self,
        callee: VmValue,
        args: &[VmValue],
    ) -> Result<(), vn_types::NativeError> {
        crate::exec::contract::verify_call(self, callee, args)
    }

    fn method(&mut self, recv: VmValue, name: &str) -> Option<VmValue> {
        self.bound_method(recv, name)
    }

    fn user_to_string(&mut self, value: VmValue) -> Option<VmValue> {
        let class = crate::exec::props::get_class(value, &self.heap)?;
        let declared = class.find_method("toString")?;
        self.heap.closure_of(declared)?;
        self.bound_method(value, "toString")
    }

    fn spawn_vm(&mut self, callee: VmValue, args: &[VmValue]) -> Result<VmValue, String> {
        self.spawn_internal(callee, args)
    }

    fn suspend_timer(&mut self, ms: u64) -> VmValue {
        let promise = crate::native_provider::natives().sleep_task(ms);
        self.task_from_host(promise, vn_types::HostOpen::Plain)
    }

    fn task_new(&mut self) -> VmValue {
        crate::task::alloc_handle(&mut self.heap, crate::task::TaskCell::pending())
    }

    fn task_resolved(&mut self, value: VmValue) -> VmValue {
        self.host_task_resolved(value)
    }

    fn alloc_instance_of(&mut self, class_id: u32) -> Option<VmValue> {
        let class = ClassObj::find_by_id(class_id)?;
        let instance = std::ops::DerefMut::deref_mut(&mut self.heap)
            .alloc_instance(&class)
            .0;
        Some(VmValue::from_heap(instance))
    }

    fn find_class_id(&mut self, module: &str, name: &str) -> Option<u32> {
        if let Some(class) = ClassObj::find_by_home(module, name) {
            return Some(class.id);
        }
        self.load_module(module).ok()?;
        ClassObj::find_by_home(module, name).map(|class| class.id)
    }

    fn take_worker_entry(&mut self) -> bool {
        self.worker_entry.replace(false)
    }

    fn task_rejected(&mut self, value: VmValue) -> VmValue {
        self.host_task_rejected(value)
    }

    fn task_from_host(
        &mut self,
        promise: vn_types::HostPromise,
        open: vn_types::HostOpen,
    ) -> VmValue {
        self.host_task_from_host(promise, open)
    }

    fn alloc_bigint(&mut self, value: num_bigint::BigInt) -> VmValue {
        self.heap.alloc_bigint(value)
    }

    fn alloc_decimal(&mut self, value: bigdecimal::BigDecimal) -> VmValue {
        self.heap.alloc_decimal(value)
    }

    fn alloc_map(&mut self, entries: Vec<(VmValue, VmValue)>) -> VmValue {
        self.host_alloc_map(entries)
    }

    fn alloc_set(&mut self, items: Vec<VmValue>) -> VmValue {
        self.host_alloc_set(items)
    }

    fn alloc_enum_variant(&mut self, data: vn_types::value::EnumVariantData) -> VmValue {
        self.heap.alloc_enum_variant_vm(data)
    }

    fn alloc_bound_native(
        &mut self,
        receiver: VmValue,
        func: NativeFn,
        name: &'static str,
        mask: u64,
    ) -> VmValue {
        self.host_alloc_bound_native(receiver, func, name, mask)
    }

    fn task_gather(&mut self, tasks: VmValue) -> Result<VmValue, String> {
        self.std_error_class(vn_core::StdErrorClass::Cancelled);
        isolates::gather_tasks(self, tasks)
    }

    fn task_yield(&mut self) -> VmValue {
        crate::task::alloc_handle(&mut self.heap, crate::task::TaskCell::yielded())
    }

    fn task_cancel(&mut self, task: VmValue) -> Result<(), String> {
        self.host_task_cancel(task)
    }

    fn resources(&mut self) -> &mut ResourceStore {
        unsafe { &mut *self.resources.get() }
    }

    fn resume_generator(&mut self, generator: VmValue, closing: bool) -> vn_types::NativeFnResult {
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

    fn close_async_generator(&mut self, generator: VmValue) -> VmValue {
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

    fn close_generator(&mut self, generator: VmValue) -> Result<(), vn_types::NativeError> {
        let Some(state) = self.heap.generator_of(generator) else {
            return Ok(());
        };
        self.close_generator_state(&state)
            .map_err(vn_types::NativeError::from)
    }

    fn as_bigint(&self, v: VmValue) -> Option<num_bigint::BigInt> {
        self.heap.bigint_of(v)
    }

    fn as_decimal(&self, v: VmValue) -> Option<bigdecimal::BigDecimal> {
        self.heap.decimal_of(v)
    }

    fn as_range(&self, v: VmValue) -> Option<vn_types::value::RangeData> {
        self.heap.range_of(v)
    }

    fn as_map(&self, v: VmValue) -> Option<vn_types::value::MapRef> {
        self.heap.map_of(v)
    }

    fn as_set(&self, v: VmValue) -> Option<vn_types::value::SetRef> {
        self.heap.set_of(v)
    }

    fn is_static_receiver(&self, v: VmValue) -> bool {
        self.heap.is_static_receiver(v)
    }

    fn alloc_range_data(&mut self, range: vn_types::value::RangeData) -> VmValue {
        self.heap.alloc_range_data(range)
    }

    fn call_static(&mut self, f: NativeFn) -> VmValue {
        vn_types::call_static_with(f)
    }

    fn get_class(&self, name: &str) -> Option<std::rc::Rc<ClassObj>> {
        self.heap.get_intrinsic_class(name)
    }

    fn register_class(&mut self, name: &str, cls: std::rc::Rc<ClassObj>) {
        self.heap.set_intrinsic_class(name, cls);
    }

    fn class_from_value(&self, value: VmValue) -> Option<std::rc::Rc<ClassObj>> {
        if !value.is_heap() {
            return None;
        }
        match self.heap.get(value.as_heap()) {
            Some(crate::heap::HeapObj::Class(cls)) => Some(cls.clone()),
            Some(_) | None => None,
        }
    }

    fn current_source_file(&self) -> Option<String> {
        self.host_current_source_file()
    }

    fn spawn_isolate(
        &mut self,
        module_path: &str,
        export_name: &str,
        args: Vec<vn_types::value::SendValue>,
    ) -> Result<vn_types::HostPromise, String> {
        self.host_spawn_isolate(module_path, export_name, args)
    }

    fn alloc_instance(&mut self, class_name: &str) -> Option<VmValue> {
        self.host_alloc_instance(class_name)
    }

    fn get_function_location(&self, func_val: VmValue) -> Option<(String, String)> {
        self.host_get_function_location(func_val)
    }

    fn load_module(&mut self, specifier: &str) -> Result<VmValue, String> {
        self.load_module(specifier).map_err(|e| format!("{:?}", e))
    }

    fn to_sendable(&self, val: VmValue) -> Result<vn_types::value::SendValue, String> {
        sendable::to_sendable(self, val)
    }

    fn parse_json(&mut self, text: &str) -> Result<VmValue, String> {
        self.json_parse(text)
    }

    fn stringify_json(&mut self, value: VmValue) -> Result<String, String> {
        self.json_stringify(value)
    }

    fn parse_toml(&mut self, text: &str) -> Result<VmValue, String> {
        crate::exec::ctx_toml::toml_parse(self, text)
    }

    fn stringify_toml(&mut self, value: VmValue) -> Result<String, String> {
        crate::exec::ctx_toml::toml_stringify(self, value)
    }

    fn parse_csv(
        &mut self,
        text: &str,
        delimiter: u8,
        has_header: bool,
        trim: bool,
    ) -> Result<VmValue, String> {
        self.host_parse_csv(text, delimiter, has_header, trim)
    }

    fn stringify_csv(&mut self, value: VmValue, delimiter: u8) -> Result<String, String> {
        crate::exec::ctx_csv::stringify_csv(self, value, delimiter)
    }

    fn capabilities(&self) -> &vn_types::capabilities::CapabilitySet {
        &self.capabilities
    }

    fn print_silent(&self) -> bool {
        self.print_silent
    }

    fn define_metadata(&mut self, target: VmValue, key: &str, value: VmValue) {
        self.host_define_metadata(target, key, value)
    }

    fn get_metadata(&self, target: VmValue, key: &str) -> Option<VmValue> {
        self.host_get_metadata(target, key)
    }

    fn has_metadata(&self, target: VmValue, key: &str) -> bool {
        self.host_has_metadata(target, key)
    }
}
