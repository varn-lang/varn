use super::cells::SlotState;
use super::obj::HeapObj;
use super::structs::HeapInner;
use crate::value::VmValue;
use vn_types::value::{InstanceData, InstanceRef};
use vn_types::{ClassObj, HeapRef, NativeFn};

impl HeapInner {
    #[inline]
    pub(crate) fn alloc_native_fn(
        &mut self,
        f: NativeFn,
        name: &'static str,
        mask: u64,
    ) -> VmValue {
        VmValue::from_heap(self.alloc(HeapObj::NativeFn(f, name, mask)))
    }

    #[inline(always)]
    pub fn alloc(&mut self, obj: HeapObj) -> HeapRef {
        if let Some(h) = &self.hotspot {
            h.borrow_mut().record_alloc(obj.tag().name());
        }
        if Self::born_old(&obj) {
            return self.alloc_old(obj);
        }
        vn_types::memory::ExternalLedger::grow(super::bytes::held_by(&obj) as usize);
        let idx = self.cells.alloc(obj, SlotState::Young);
        self.young.born.push(idx);
        idx
    }

    pub(crate) fn note_new_cell(&mut self, r: HeapRef) {
        let external = super::bytes::external_bytes(&self.cells, r);
        vn_types::memory::ExternalLedger::grow(external as usize);
    }

    pub(crate) fn alloc_instance(&mut self, class: &ClassObj) -> (HeapRef, InstanceRef) {
        if let Some(h) = &self.hotspot {
            h.borrow_mut().record_alloc("instance");
        }
        let size = InstanceData::payload_size_of(class);
        let (r, inst) = self.cells.alloc_instance(class.id, size, SlotState::Young);
        self.young.born.push(r);
        (r, inst)
    }

    pub(crate) fn alloc_object_cell(
        &mut self,
        shape: vn_types::ShapeRef,
        n: usize,
        values: &[VmValue],
    ) -> VmValue {
        if let Some(h) = &self.hotspot {
            h.borrow_mut().record_alloc("object");
        }
        let r = self.cells.alloc_object(shape, n, values, SlotState::Young);
        self.young.born.push(r);
        VmValue::from_heap(r)
    }

    pub fn alloc_array_repr(
        &mut self,
        tuple: bool,
        repr: vn_types::vm_value::ArrayRepr,
    ) -> VmValue {
        if let Some(h) = &self.hotspot {
            h.borrow_mut()
                .record_alloc(if tuple { "tuple" } else { "array" });
        }
        let r = self.cells.alloc_array(tuple, repr, SlotState::Young);
        self.young.born.push(r);
        self.note_new_cell(r);
        VmValue::from_heap(r)
    }

    pub(crate) fn alloc_array_copy_vm(
        &mut self,
        source: vn_types::VmArray,
        range: std::ops::Range<usize>,
    ) -> VmValue {
        if range.len() > super::cells::INLINE_ARRAY_MAX {
            return self.alloc_array_repr(false, source.slice_repr(range.start, range.end));
        }
        if let Some(h) = &self.hotspot {
            h.borrow_mut().record_alloc("array");
        }
        let r = self.cells.alloc_array_copy(source, range, SlotState::Young);
        self.young.born.push(r);
        self.note_new_cell(r);
        VmValue::from_heap(r)
    }

    #[inline(always)]
    pub(crate) fn alloc_array_inline_vm(
        &mut self,
        tuple: bool,
        storage: vn_core::ArrayStorage,
        items: &[VmValue],
    ) -> VmValue {
        if let Some(h) = &self.hotspot {
            h.borrow_mut()
                .record_alloc(if tuple { "tuple" } else { "array" });
        }
        let r = self
            .cells
            .alloc_array_inline(tuple, storage, items, SlotState::Young);
        self.young.born.push(r);
        self.note_new_cell(r);
        VmValue::from_heap(r)
    }

    pub(crate) fn alloc_object_pairs<I>(&mut self, pairs: I) -> VmValue
    where
        I: IntoIterator<Item = (vn_types::RuntimeString, VmValue)>,
    {
        let (shape, values) = vn_types::value::ObjData::pairs_layout(pairs);
        self.alloc_object_cell(shape, values.len(), &values)
    }

    fn alloc_old(&mut self, obj: HeapObj) -> HeapRef {
        let identity = Self::identity_key(&obj);
        let idx = self.cells.alloc(obj, SlotState::Old);
        self.note_old(idx);
        if let Some(key) = identity {
            self.identity_index.insert(key, idx);
        }
        self.remember(idx);
        idx
    }

    pub(crate) fn note_old(&mut self, r: HeapRef) {
        self.cells.old_bytes +=
            self.cells.cell_bytes(r) + super::bytes::external_bytes(&self.cells, r);
    }
}
