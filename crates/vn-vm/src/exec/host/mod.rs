mod alloc;
mod buffers;
mod delegated;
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
        self.host_write_stdout(text)
    }

    fn alloc_str(&mut self, s: &str) -> VmValue {
        self.heap.alloc_str_dynamic(s)
    }

    fn map_key(&mut self, v: VmValue) -> Result<vn_types::value::MapKey, vn_types::NativeError> {
        self.host_map_key(v)
    }

    fn find_key(&self, v: VmValue) -> Option<vn_types::value::MapKey> {
        self.find_map_key(v)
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

    fn map_set(&mut self, map: VmValue, key: VmValue, value: VmValue) {
        self.store_in_map(map, key, value);
    }

    fn set_add(&mut self, set: VmValue, item: VmValue) {
        self.store_in_set(set, item);
    }

    fn collection_write_barrier(&mut self, parent: VmValue, child: VmValue) {
        self.host_collection_write_barrier(parent, child)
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

    fn text_arg<'a>(&self, arg: &'a VmValue) -> Option<vn_types::TextArg<'a>> {
        self.heap.text_arg(arg)
    }

    fn str_sub(&mut self, base: &vn_types::TextArg<'_>, start: usize, len: usize) -> VmValue {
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
        v.is_sso() || (v.is_heap() && matches!(self.heap.get(v.as_heap()), Some(HeapObj::Str(..))))
    }

    fn is_array(&self, v: VmValue) -> bool {
        self.host_is_array(v)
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
        self.host_array_repack(arr, storage)
    }

    fn array_set(&mut self, arr: VmValue, idx: usize, val: VmValue) {
        crate::heap_array::array_set(&mut self.heap, arr, idx, val)
    }

    fn array_index_of(&self, arr: VmValue, needle: VmValue, from_end: bool) -> Option<usize> {
        crate::heap_array::array_index_of(&self.heap, arr, needle, from_end)
    }

    fn array_fill_range(&mut self, arr: VmValue, value: VmValue, start: usize, end: usize) -> bool {
        crate::heap_array::array_fill_range(&self.heap, arr, value, start, end)
    }

    fn array_append(&mut self, into: VmValue, from: VmValue, spare: usize) -> bool {
        crate::heap_array::array_append(&mut self.heap, into, from, spare)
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

    fn array_slice(&mut self, arr: VmValue, start: usize, end: usize) -> VmValue {
        crate::heap_array::array_slice(&mut self.heap, arr, start, end)
    }

    fn array_join(
        &mut self,
        arr: VmValue,
        separator: &str,
    ) -> Result<VmValue, vn_types::NativeError> {
        Ok(crate::exec::strings::join_array(
            arr,
            separator,
            &mut self.heap,
        )?)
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

    fn get_object_shape(&self, obj: VmValue) -> Option<vn_types::ShapeRef> {
        self.host_get_object_shape(obj)
    }

    fn alloc_object(&mut self) -> VmValue {
        self.heap.alloc_object()
    }

    fn alloc_object_with_shape(
        &mut self,
        shape: vn_types::ShapeRef,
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
        self.host_enum_variant_name(value)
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
        self.host_user_to_string(value)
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
        self.host_alloc_instance_of(class_id)
    }

    fn find_class_id(&mut self, module: &str, name: &str) -> Option<u32> {
        self.host_find_class_id(module, name)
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

    fn alloc_enum_variant(
        &mut self,
        class_id: u32,
        def: &vn_types::value::VariantDef,
        slots: &[VmValue],
    ) -> VmValue {
        self.heap.define_variant(class_id, def, slots)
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

    fn task_gather(
        &mut self,
        tasks: VmValue,
        rule: vn_types::GatherRule,
    ) -> Result<VmValue, String> {
        isolates::gather_tasks(self, tasks, rule)
    }

    fn task_yield(&mut self) -> VmValue {
        let turn = self.queue().turn();
        crate::task::alloc_handle(&mut self.heap, turn)
    }

    fn task_cancel(&mut self, task: VmValue) -> Result<(), String> {
        self.host_task_cancel(task)
    }

    fn resources(&mut self) -> &mut ResourceStore {
        unsafe { &mut *self.resources.get() }
    }

    fn fresh_cursor(&mut self, cursor: VmValue) -> vn_types::NativeFnResult {
        ExecCtx::fresh_cursor(self, cursor).map_err(vn_types::NativeError::from)
    }

    fn generator_done(&self, generator: VmValue) -> bool {
        self.heap
            .generator_of(generator)
            .is_none_or(|state| state.is_done())
    }

    fn step_of(&mut self, item: Option<VmValue>) -> vn_types::NativeFnResult {
        ExecCtx::step_of(self, item).map_err(vn_types::NativeError::from)
    }

    fn resume_generator(&mut self, generator: VmValue, closing: bool) -> vn_types::NativeFnResult {
        self.host_resume_generator(generator, closing)
    }

    fn close_async_generator(&mut self, generator: VmValue) -> VmValue {
        self.host_close_async_generator(generator)
    }

    fn close_generator(&mut self, generator: VmValue) -> Result<(), vn_types::NativeError> {
        self.host_close_generator(generator)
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

    fn get_class(&self, name: &str) -> Option<std::rc::Rc<ClassObj>> {
        self.heap.get_intrinsic_class(name)
    }

    fn register_class(&mut self, name: &str, cls: std::rc::Rc<ClassObj>) {
        self.heap.set_intrinsic_class(name, cls);
    }

    fn class_from_value(&self, value: VmValue) -> Option<std::rc::Rc<ClassObj>> {
        self.host_class_from_value(value)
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

    fn stringify_json(&mut self, value: VmValue) -> Result<VmValue, String> {
        self.json_text(value)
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

impl vn_types::Sandbox for ExecCtx {
    fn fs_root(&self) -> Option<&std::path::Path> {
        self.fs_root.as_deref()
    }

    fn capabilities(&self) -> &vn_types::capabilities::CapabilitySet {
        &self.capabilities
    }

    fn print_silent(&self) -> bool {
        self.print_silent
    }
}
