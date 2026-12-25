use super::cells::{INLINE_ARRAY_MAX, TABLE_INLINE_MAX, UNSIZED_TABLE_ENTRIES};
use super::obj::HeapObj;
use super::structs::HeapInner;
use crate::value::VmValue;
use vn_types::vm_value::ArrayRepr;

impl HeapInner {
    pub(crate) fn alloc_array_vm(
        &mut self,
        storage: vn_core::ArrayStorage,
        items: Vec<VmValue>,
    ) -> VmValue {
        self.alloc_items(false, storage, items)
    }

    pub(crate) fn alloc_array_filled_vm(&mut self, len: usize, value: VmValue) -> VmValue {
        if len <= INLINE_ARRAY_MAX {
            return self.alloc_array_inferred_vm(vec![value; len]);
        }
        self.alloc_array_repr(false, ArrayRepr::filled(value, len))
    }

    pub(crate) fn alloc_array_inferred_vm(&mut self, items: Vec<VmValue>) -> VmValue {
        let storage = ArrayRepr::infer_storage(&items);
        self.alloc_items(false, storage, items)
    }

    pub fn alloc_array_slice_vm(
        &mut self,
        storage: vn_core::ArrayStorage,
        items: &[VmValue],
    ) -> VmValue {
        if items.len() <= INLINE_ARRAY_MAX {
            self.alloc_array_inline_vm(false, storage, items)
        } else {
            self.alloc_items(false, storage, items.to_vec())
        }
    }

    pub fn alloc_tuple_vm(&mut self, items: Vec<VmValue>) -> VmValue {
        let storage = ArrayRepr::infer_storage(&items);
        self.alloc_items(true, storage, items)
    }

    pub(crate) fn alloc_tuple_slice_vm(&mut self, items: &[VmValue]) -> VmValue {
        let storage = ArrayRepr::infer_storage(items);
        if items.len() <= INLINE_ARRAY_MAX {
            self.alloc_array_inline_vm(true, storage, items)
        } else {
            self.alloc_items(true, storage, items.to_vec())
        }
    }

    fn alloc_items(
        &mut self,
        tuple: bool,
        storage: vn_core::ArrayStorage,
        items: Vec<VmValue>,
    ) -> VmValue {
        if items.len() <= INLINE_ARRAY_MAX {
            self.alloc_array_inline_vm(tuple, storage, &items)
        } else {
            self.alloc_array_repr(tuple, ArrayRepr::from_storage_owned(storage, items))
        }
    }

    pub fn alloc_object(&mut self) -> VmValue {
        self.alloc_object_cell(vn_types::root_shape(), 0, &[])
    }

    pub(crate) fn alloc_object_with_shape(
        &mut self,
        shape: vn_types::ShapeRef,
        values: Vec<VmValue>,
    ) -> VmValue {
        self.alloc_object_with_shape_slice(shape, &values)
    }

    pub fn alloc_object_with_shape_slice(
        &mut self,
        shape: vn_types::ShapeRef,
        values: &[VmValue],
    ) -> VmValue {
        shape.in_slot_order(values, |placed| {
            self.alloc_object_cell(shape, placed.len(), placed)
        })
    }

    pub fn alloc_map_sized(&mut self, hint: usize) -> VmValue {
        if hint > TABLE_INLINE_MAX {
            return self.alloc_map_vm(vn_types::value::ValueMap::with_capacity(hint));
        }
        if let Some(h) = &self.hotspot {
            h.borrow_mut()
                .record_alloc(vn_core::RuntimeKind::Map.name());
        }
        let entries = if hint == 0 {
            UNSIZED_TABLE_ENTRIES
        } else {
            hint
        };
        let r = self
            .cells
            .alloc_map_inline(entries, super::cells::SlotState::Young);
        self.young.born.push(r);
        VmValue::from_heap(r)
    }

    pub(crate) fn alloc_set_of(&mut self, keys: &[vn_types::value::MapKey]) -> VmValue {
        use super::cells::SlotState;
        if let Some(h) = &self.hotspot {
            h.borrow_mut()
                .record_alloc(vn_core::RuntimeKind::Set.name());
        }
        let r = if keys.len() > TABLE_INLINE_MAX {
            let set = vn_types::value::ValueSet::with_capacity(keys.len());
            self.cells.alloc_set(set, SlotState::Young)
        } else {
            let entries = if keys.is_empty() {
                UNSIZED_TABLE_ENTRIES
            } else {
                keys.len()
            };
            self.cells.alloc_set_inline(entries, SlotState::Young)
        };
        if let HeapObj::Set(set) = self.cells.get(r) {
            let set = set.write();
            for key in keys {
                set.insert(*key);
            }
        }
        self.young.born.push(r);
        VmValue::from_heap(r)
    }

    pub fn map_put(&mut self, map: VmValue, key: vn_types::value::MapKey, val: VmValue) {
        if let Some(HeapObj::Map(m)) = self.get(map.as_heap()) {
            m.write().insert(key, val);
        }
    }

    #[inline(always)]
    pub(crate) fn alloc_map_vm(&mut self, map: vn_types::value::ValueMap) -> VmValue {
        if let Some(h) = &self.hotspot {
            h.borrow_mut()
                .record_alloc(vn_core::RuntimeKind::Map.name());
        }
        let r = self.cells.alloc_map(map, super::cells::SlotState::Young);
        self.young.born.push(r);
        VmValue::from_heap(r)
    }
}
