use super::obj::HeapObj;
use super::str::HeapStr;
use super::structs::Heap;
use crate::value::VmValue;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::sync::Arc;
use vn_types::{value::MapKey, ClassObj, NativeCtx, NativeFn, ResourceStore};

impl NativeCtx for Heap {
    fn int_val(&mut self, n: i64) -> VmValue {
        self.deref_mut().make_int(n)
    }

    fn alloc_str(&mut self, s: &str) -> VmValue {
        self.deref_mut().alloc_str_dynamic(s)
    }

    fn alloc_str_owned(&mut self, s: String) -> VmValue {
        self.deref_mut().alloc_str_dynamic(&s)
    }

    fn alloc_bound_native(
        &mut self,
        receiver: VmValue,
        func: NativeFn,
        name: &'static str,
        mask: u64,
    ) -> VmValue {
        self.deref_mut()
            .alloc_bound_native(receiver, func, name, mask)
    }

    fn alloc_map(&mut self, entries: Vec<(VmValue, VmValue)>) -> VmValue {
        let map = self.deref_mut().alloc_map_sized(entries.len());
        for (key, value) in entries {
            let key = self.deref_mut().canonical_map_key(key);
            self.deref_mut().map_put(map, key, value);
        }
        map
    }

    fn alloc_set(&mut self, items: Vec<VmValue>) -> VmValue {
        let heap = self.deref_mut();
        let keys: Vec<MapKey> = items
            .into_iter()
            .map(|item| heap.canonical_map_key(item))
            .collect();
        heap.alloc_set_of(&keys)
    }

    fn alloc_enum_variant(
        &mut self,
        class_id: u32,
        def: &vn_types::value::VariantDef,
        slots: &[VmValue],
    ) -> VmValue {
        self.deref_mut().define_variant(class_id, def, slots)
    }

    fn alloc_array(&mut self, storage: vn_core::ArrayStorage, items: Vec<VmValue>) -> VmValue {
        self.alloc_array_vm(storage, items)
    }

    fn alloc_array_filled(&mut self, len: usize, value: VmValue) -> VmValue {
        self.alloc_array_filled_vm(len, value)
    }

    fn alloc_array_inferred(&mut self, items: Vec<VmValue>) -> VmValue {
        self.alloc_array_inferred_vm(items)
    }

    fn alloc_tuple(&mut self, items: Vec<VmValue>) -> VmValue {
        self.alloc_tuple_vm(items)
    }

    fn alloc_object(&mut self) -> VmValue {
        self.deref_mut().alloc_object()
    }

    fn alloc_object_with_shape(
        &mut self,
        shape: vn_types::ShapeRef,
        values: Vec<VmValue>,
    ) -> VmValue {
        self.deref_mut().alloc_object_with_shape(shape, values)
    }

    fn alloc_range(&mut self, start: i64, end: i64, inclusive: bool) -> VmValue {
        self.deref_mut().alloc_range(start, end, inclusive)
    }

    fn alloc_fn(&mut self, f: NativeFn, name: &'static str, mask: u64) -> VmValue {
        self.alloc_native_fn(f, name, mask)
    }

    fn alloc_class(&mut self, class: Rc<ClassObj>) -> VmValue {
        self.deref_mut().alloc_class_vm(class)
    }

    fn char_at(&self, text: VmValue, index: i64) -> VmValue {
        self.deref().char_at(text, index)
    }

    fn is_string(&self, v: VmValue) -> bool {
        self.deref().is_string(v)
    }

    fn is_array(&self, v: VmValue) -> bool {
        v.is_heap() && matches!(self.get(v.as_heap()), Some(HeapObj::Array(_)))
    }

    fn str_repr(&self, v: VmValue) -> String {
        self.deref().str_repr(v)
    }

    fn str_repr_borrowed<'a>(&'a self, v: VmValue) -> std::borrow::Cow<'a, str> {
        self.deref().str_repr_borrowed(v)
    }

    fn str_owned(&self, v: VmValue) -> Option<String> {
        self.deref().str_owned(v)
    }

    fn str_shared(&self, v: VmValue) -> Option<std::sync::Arc<str>> {
        if v.is_sso() {
            let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
            return Some(std::sync::Arc::from(v.sso_as_str(&mut buf)));
        }
        if v.is_heap()
            && let Some(HeapObj::Str(s)) = self.get(v.as_heap())
        {
            return Some(s.to_shared());
        }
        None
    }

    fn text_arg<'a>(
        &self,
        arg: &'a VmValue,
        slot: &'a mut vn_types::TextSlot,
    ) -> Option<vn_types::TextArg<'a>> {
        if !arg.is_heap() {
            return None;
        }
        let cell = arg.as_heap();
        let Some(HeapObj::Str(held)) = self.get(cell) else {
            return None;
        };
        let ascii = held.is_ascii();
        Some(match held {
            HeapStr::Ext { .. } => slot.copy(held.to_shared(), ascii),
            HeapStr::Shared(..)
            | HeapStr::Inline { .. }
            | HeapStr::View { .. }
            | HeapStr::Trace { .. } => vn_types::TextArg {
                text: unsafe { std::mem::transmute::<&str, &'a str>(held.as_str()) },
                charset: vn_types::Charset::of(ascii),
                source: vn_types::TextSource::Cell(cell),
            },
        })
    }

    fn str_sub(&mut self, base: &vn_types::TextArg<'_>, start: usize, len: usize) -> VmValue {
        self.deref_mut().alloc_native_substr(base, start, len)
    }

    fn str_is_ascii(&self, v: VmValue) -> bool {
        if v.is_sso() {
            let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
            return v.sso_as_str(&mut buf).is_ascii();
        }
        if v.is_heap()
            && let Some(HeapObj::Str(s)) = self.get(v.as_heap())
        {
            return s.is_ascii();
        }
        false
    }

    fn array_len(&self, arr: VmValue) -> usize {
        crate::heap_array::array_len(self, arr)
    }

    fn array_index_of(&self, arr: VmValue, needle: VmValue, from_end: bool) -> Option<usize> {
        crate::heap_array::array_index_of(self, arr, needle, from_end)
    }

    fn array_get(&self, arr: VmValue, idx: usize) -> Option<VmValue> {
        crate::heap_array::array_get(self, arr, idx)
    }

    fn array_set(&mut self, arr: VmValue, idx: usize, val: VmValue) {
        crate::heap_array::array_set(self, arr, idx, val)
    }

    fn array_push(&mut self, arr: VmValue, val: VmValue) {
        crate::heap_array::array_push(self, arr, val)
    }

    fn array_pop(&mut self, arr: VmValue) -> Option<VmValue> {
        crate::heap_array::array_pop(self, arr)
    }

    fn array_for_each(&self, arr: VmValue, f: &mut dyn FnMut(VmValue, usize)) {
        crate::heap_array::array_for_each(self, arr, f)
    }

    fn is_object(&self, v: VmValue) -> bool {
        if v.is_heap() {
            matches!(self.get(v.as_heap()), Some(HeapObj::Object(_)))
        } else {
            false
        }
    }

    fn object_for_each(&self, obj: VmValue, f: &mut dyn FnMut(&str, VmValue)) {
        if obj.is_heap()
            && let Some(HeapObj::Object(o)) = self.get(obj.as_heap())
        {
            let g = o.borrow();
            for (k, v) in g.iter() {
                f(k.as_ref(), v);
            }
        }
    }

    fn array_slice(&mut self, arr: VmValue, start: usize, end: usize) -> VmValue {
        crate::heap_array::array_slice(self, arr, start, end)
    }

    fn array_join(
        &mut self,
        arr: VmValue,
        separator: &str,
    ) -> Result<VmValue, vn_types::NativeError> {
        Ok(crate::exec::strings::join_array(arr, separator, self)?)
    }

    fn get_object_shape(&self, obj: VmValue) -> Option<vn_types::ShapeRef> {
        if obj.is_heap()
            && let Some(HeapObj::Object(o)) = self.get(obj.as_heap())
        {
            return Some(o.borrow().shape());
        }
        None
    }

    fn get_field(&self, obj: VmValue, key: &str) -> Option<VmValue> {
        if obj.is_heap() {
            if let Some(HeapObj::Object(o)) = self.get(obj.as_heap()) {
                return o.borrow().get_field(key);
            }
            if let Some(HeapObj::Module(m)) = self.get(obj.as_heap()) {
                let slot = m.export_map.get(key).copied()?;
                return m.get_slot(slot);
            }
        }
        None
    }

    fn set_field(&mut self, obj: VmValue, key: &str, val: VmValue) {
        if obj.is_heap() {
            let raw_idx = obj.as_heap();
            if let Some(HeapObj::Object(o)) = self.get(raw_idx) {
                o.set_field(Arc::from(key), val);
                self.write_barrier(raw_idx, val);
            } else if let Some(HeapObj::Module(m)) = self.get_mut(raw_idx) {
                if let Some(s) = m.export_map.get(key).copied() {
                    Rc::make_mut(m).set_slot(s, val);
                } else {
                    let m = Rc::make_mut(m);
                    let slot = m.exports.len();
                    m.exports.push(val);
                    m.export_map.insert(Arc::from(key), slot);
                }
                self.write_barrier(raw_idx, val);
            }
        }
    }

    fn finalize(&mut self, obj: VmValue) -> VmValue {
        obj
    }

    fn call_vm(
        &mut self,
        _callee: VmValue,
        _args: &[VmValue],
    ) -> Result<VmValue, vn_types::NativeError> {
        Err(vn_types::NativeError::failure(
            "call_vm unavailable on bare Heap (use ExecCtx)",
        ))
    }

    fn spawn_vm(&mut self, _callee: VmValue, _args: &[VmValue]) -> Result<VmValue, String> {
        Err("spawn_vm unavailable on bare Heap (use ExecCtx)".into())
    }

    fn suspend_timer(&mut self, _ms: u64) -> VmValue {
        VmValue::null()
    }

    fn resources(&mut self) -> &mut ResourceStore {
        panic!("resources() unavailable on bare Heap")
    }

    fn as_bigint(&self, v: VmValue) -> Option<num_bigint::BigInt> {
        self.deref().bigint_of(v)
    }

    fn as_decimal(&self, v: VmValue) -> Option<bigdecimal::BigDecimal> {
        self.deref().decimal_of(v)
    }

    fn as_range(&self, v: VmValue) -> Option<vn_types::value::RangeData> {
        self.deref().range_of(v)
    }

    fn as_map(&self, v: VmValue) -> Option<vn_types::value::MapRef> {
        self.deref().map_of(v)
    }

    fn as_set(&self, v: VmValue) -> Option<vn_types::value::SetRef> {
        self.deref().set_of(v)
    }

    fn is_static_receiver(&self, v: VmValue) -> bool {
        self.deref().is_static_receiver(v)
    }

    fn alloc_range_data(&mut self, range: vn_types::value::RangeData) -> VmValue {
        self.deref_mut().alloc_range_data(range)
    }

    fn alloc_bigint(&mut self, value: num_bigint::BigInt) -> VmValue {
        self.deref_mut().alloc_bigint(value)
    }

    fn alloc_decimal(&mut self, value: bigdecimal::BigDecimal) -> VmValue {
        self.deref_mut().alloc_decimal(value)
    }

    fn map_key(&mut self, v: VmValue) -> Result<MapKey, vn_types::NativeError> {
        Ok(self.deref_mut().canonical_map_key(v))
    }

    fn find_key(&self, v: VmValue) -> Option<MapKey> {
        self.lookup_map_key(v)
    }

    fn str_map_key(&mut self, s: &str) -> MapKey {
        match VmValue::try_from_sso(s) {
            Some(v) => MapKey(v),
            None => MapKey(self.deref_mut().alloc_str_interned(s)),
        }
    }

    fn sealed_element(&self, container: VmValue, position: usize, value: VmValue) -> VmValue {
        crate::exec::reified::sealed_element(self, container, position, value)
    }

    fn class_home_id(&mut self, module: &str, name: &str) -> u32 {
        let inner: &super::structs::HeapInner = self;
        inner.class_home_id(module, name)
    }

    fn collection_write_barrier(&mut self, parent: VmValue, child: VmValue) {
        if parent.is_heap() {
            self.deref_mut().write_barrier(parent.as_heap(), child);
        }
    }

    fn get_class(&self, name: &str) -> Option<std::rc::Rc<ClassObj>> {
        self.get_intrinsic_class(name)
    }

    fn register_class(&mut self, name: &str, cls: std::rc::Rc<ClassObj>) {
        self.set_intrinsic_class(name, cls);
    }
}

impl vn_types::Buffers for Heap {
    fn alloc_buffer(&mut self, size: usize) -> VmValue {
        self.deref_mut()
            .alloc_vm_buffer(vn_types::VmBuffer::new(size))
    }

    fn alloc_buffer_from_bytes(&mut self, bytes: &[u8]) -> VmValue {
        self.deref_mut()
            .alloc_vm_buffer(vn_types::VmBuffer::from_bytes(bytes))
    }
}

impl vn_types::Sandbox for Heap {}
