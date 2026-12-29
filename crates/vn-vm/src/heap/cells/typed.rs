use super::{body, header, CellSpace, SlotState};
use crate::heap::obj::HeapObj;
use vn_types::cell::CELL_CLASS_LARGE;
use vn_types::value::{
    InstanceData, InstanceRef, ObjData, ShapeRef, VariantData, VariantDef, VariantRef,
};
use vn_types::HeapRef;

pub(crate) const TABLE_INLINE_MAX: usize = 8;
pub(crate) const UNSIZED_TABLE_ENTRIES: usize = 4;

impl CellSpace {
    #[inline(always)]
    pub(crate) fn alloc(&mut self, obj: HeapObj, state: SlotState) -> HeapRef {
        let r = self.take_cell(std::mem::size_of::<HeapObj>(), 0, state);
        Self::place(r, obj);
        r
    }

    #[inline]
    pub(crate) fn alloc_instance(
        &mut self,
        class_id: u32,
        payload_size: u32,
        state: SlotState,
    ) -> (HeapRef, InstanceRef) {
        use vn_types::cell::CELL_KIND_INSTANCE;
        let r = self.take_cell(
            vn_types::cell::instance_colocated_body_bytes(payload_size),
            CELL_KIND_INSTANCE,
            state,
        );
        let data = (r.addr() as usize + vn_types::cell::INST_CELL_DATA_OFF) as *mut u8;
        let inst = unsafe { InstanceData::init_at(data, class_id, payload_size) };
        (r, inst)
    }

    #[inline]
    pub(crate) fn alloc_variant(
        &mut self,
        def: &'static VariantDef,
        class_id: u32,
        slots: impl Iterator<Item = vn_types::VmValue>,
        state: SlotState,
    ) -> HeapRef {
        let r = self.take_cell(
            VariantData::bytes_for(def.fields.len()),
            vn_types::cell::CELL_KIND_VARIANT,
            state,
        );
        unsafe { VariantRef::init_at(body::<u8>(r), def, class_id, slots) };
        r
    }

    #[inline]
    pub(crate) fn alloc_object(
        &mut self,
        shape: ShapeRef,
        n: usize,
        values: &[vn_types::VmValue],
        state: SlotState,
    ) -> HeapRef {
        let tail = std::mem::size_of::<HeapObj>();
        let r = self.take_cell(tail + ObjData::bytes_for(n), 0, state);
        let obj = unsafe { ObjData::init_at(body::<u8>(r).add(tail), shape, n, values) };
        Self::place(r, HeapObj::Object(obj));
        r
    }

    #[inline]
    pub(crate) fn alloc_array(
        &mut self,
        tuple: bool,
        repr: vn_types::vm_value::ArrayRepr,
        state: SlotState,
    ) -> HeapRef {
        let tail = std::mem::size_of::<HeapObj>();
        let bytes = std::mem::size_of::<vn_types::vm_value::ArrayRepr>();
        let r = self.take_cell(tail + bytes, 0, state);
        let arr = unsafe { vn_types::VmArray::init_at(body::<u8>(r).add(tail).cast(), repr) };
        Self::place(
            r,
            if tuple {
                HeapObj::Tuple(arr)
            } else {
                HeapObj::Array(arr)
            },
        );
        r
    }

    #[inline(always)]
    pub(crate) fn alloc_array_inline(
        &mut self,
        tuple: bool,
        storage: vn_core::ArrayStorage,
        items: &[vn_types::VmValue],
        state: SlotState,
    ) -> HeapRef {
        use vn_types::vm_value::ArrayRepr;
        let storage = ArrayRepr::effective_storage(storage, items);
        self.place_array_inline(tuple, storage, items.len(), state, |data, cap| unsafe {
            ArrayRepr::write_inline(storage, items, data, cap)
        })
    }

    #[inline(always)]
    pub(crate) fn alloc_array_copy(
        &mut self,
        source: vn_types::VmArray,
        range: std::ops::Range<usize>,
        state: SlotState,
    ) -> HeapRef {
        let storage = source.repr().storage();
        self.place_array_inline(false, storage, range.len(), state, |data, cap| unsafe {
            source.slice_inline(range.start, range.end, data, cap)
        })
    }

    #[inline(always)]
    fn place_array_inline(
        &mut self,
        tuple: bool,
        storage: vn_core::ArrayStorage,
        len: usize,
        state: SlotState,
        fill: impl FnOnce(*mut u8, usize) -> vn_types::vm_value::ArrayRepr,
    ) -> HeapRef {
        use vn_types::cell::{CELL_CLASSES, HEADER_BYTES, MIN_INLINE_ELEMS};
        use vn_types::vm_value::ArrayRepr;
        const _: () = assert!(std::mem::align_of::<vn_types::VmValue>() <= 8);
        let elem = storage.elem_bytes();
        let tail = std::mem::size_of::<HeapObj>();
        let data_off = tail + std::mem::size_of::<ArrayRepr>();
        let wanted = if len == 0 { MIN_INLINE_ELEMS } else { len };
        let r = self.take_cell(data_off + wanted * elem, 0, state);
        let span = CELL_CLASSES[header(r).class as usize] - HEADER_BYTES;
        let cap = (span - data_off) / elem;
        let repr = fill(unsafe { body::<u8>(r).add(data_off) }, cap);
        let arr = unsafe { vn_types::VmArray::init_at(body::<u8>(r).add(tail).cast(), repr) };
        Self::place(
            r,
            if tuple {
                HeapObj::Tuple(arr)
            } else {
                HeapObj::Array(arr)
            },
        );
        r
    }

    #[inline(always)]
    pub(crate) fn alloc_map_inline(&mut self, entries: usize, state: SlotState) -> HeapRef {
        use vn_types::cell::{CELL_CLASSES, HEADER_BYTES};
        use vn_types::value::{MapRef, ValueMap};
        const _: () =
            assert!(std::mem::align_of::<(vn_types::value::MapKey, vn_types::VmValue)>() <= 8);
        let tail = std::mem::size_of::<HeapObj>();
        let table_off = tail + std::mem::size_of::<ValueMap>();
        let entry = ValueMap::entry_bytes();
        let r = self.take_cell(table_off + entries * entry, 0, state);
        let span = CELL_CLASSES[header(r).class as usize] - HEADER_BYTES;
        let cap = (span - table_off) / entry;
        let table = unsafe { ValueMap::inline(body::<u8>(r).add(table_off), cap) };
        let map = unsafe { MapRef::init_at(body::<u8>(r).add(tail).cast(), table) };
        Self::place(r, HeapObj::Map(map));
        r
    }

    #[inline(always)]
    pub(crate) fn alloc_map(
        &mut self,
        map: vn_types::value::ValueMap,
        state: SlotState,
    ) -> HeapRef {
        let tail = std::mem::size_of::<HeapObj>();
        let bytes = std::mem::size_of::<vn_types::value::ValueMap>();
        let r = self.take_cell(tail + bytes, 0, state);
        let m = unsafe { vn_types::value::MapRef::init_at(body::<u8>(r).add(tail).cast(), map) };
        Self::place(r, HeapObj::Map(m));
        r
    }

    #[inline]
    pub(crate) fn alloc_set(
        &mut self,
        set: vn_types::value::ValueSet,
        state: SlotState,
    ) -> HeapRef {
        let tail = std::mem::size_of::<HeapObj>();
        let bytes = std::mem::size_of::<vn_types::value::ValueSet>();
        let r = self.take_cell(tail + bytes, 0, state);
        let s = unsafe { vn_types::value::SetRef::init_at(body::<u8>(r).add(tail).cast(), set) };
        Self::place(r, HeapObj::Set(s));
        r
    }

    #[inline(always)]
    pub(crate) fn alloc_set_inline(&mut self, entries: usize, state: SlotState) -> HeapRef {
        use vn_types::cell::{CELL_CLASSES, HEADER_BYTES};
        use vn_types::value::{SetRef, ValueSet};
        let tail = std::mem::size_of::<HeapObj>();
        let table_off = tail + std::mem::size_of::<ValueSet>();
        let entry = ValueSet::entry_bytes();
        let r = self.take_cell(table_off + entries * entry, 0, state);
        let span = CELL_CLASSES[header(r).class as usize] - HEADER_BYTES;
        let cap = (span - table_off) / entry;
        let table = unsafe { ValueSet::inline(body::<u8>(r).add(table_off), cap) };
        let set = unsafe { SetRef::init_at(body::<u8>(r).add(tail).cast(), table) };
        Self::place(r, HeapObj::Set(set));
        r
    }

    pub(super) unsafe fn drop_object(r: HeapRef) {
        // Dispatches on the cell contents, drops them through their typed
        // `drop_at`, then drops the `HeapObj` shell itself. The shell only
        // carries the reference pointer, which has no drop glue, so the
        // contents drop exactly once.
        let obj = body::<HeapObj>(r);
        match unsafe { &*obj } {
            HeapObj::Array(a) | HeapObj::Tuple(a) => unsafe { a.drop_at() },
            HeapObj::Map(m) => unsafe { m.drop_at() },
            HeapObj::Set(t) => unsafe { t.drop_at() },
            HeapObj::Str(..)
            | HeapObj::Object(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
            | HeapObj::Class(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
            | HeapObj::Task(_)
            | HeapObj::Range(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_) => {}
            HeapObj::TaskHandle(cell) => cell.owner.clear(),
            HeapObj::Generator(state) => state.owner.clear(),
        }
        unsafe { std::ptr::drop_in_place(obj) };
    }

    #[inline(always)]
    fn place(r: HeapRef, obj: HeapObj) {
        // `HeapObj` is `#[repr(u8)]`, so its discriminant is the first byte.
        // The header kind mirrors the variant for dispatch in `header_kind`.
        let kind = unsafe { *(&obj as *const HeapObj as *const u8) };
        let h = header(r);
        h.kind = kind;
        let bits = obj.header_bits();
        h.state |= bits;
        if h.class != CELL_CLASS_LARGE {
            super::block_ref_mut(super::block_of(r.addr())).visit |= bits;
        }
        unsafe { std::ptr::write(body::<HeapObj>(r), obj) };
    }
}
