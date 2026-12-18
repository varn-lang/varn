use super::ClassObj;
use crate::vm_value::{VmValue, KIND_ENUM};
use std::cell::{RefCell, UnsafeCell};
use std::ptr;
use std::rc::Rc;
use vn_core::layout::{
    ClassLayout, FieldLayout, ScalarRepr, TypeLayout, COMPACT_BOOL_NULL, COMPACT_CHAR_NULL,
    COMPACT_F32_NULL, COMPACT_NARROW_NULL, COMPACT_REF_NULL, COMPACT_VARIANT_NULL,
};
mod reference;
mod scalars;
pub use reference::*;

thread_local! {
    static LAYOUT_CACHE: RefCell<Option<(u32, Rc<ClassLayout>)>> = const { RefCell::new(None) };
}

pub(crate) fn invalidate_layout_cache() {
    LAYOUT_CACHE.with(|cache| *cache.borrow_mut() = None);
}

#[repr(C, align(8))]
pub struct InstanceData<T: ?Sized = [UnsafeCell<u8>]> {
    pub class_id: u32,
    pub payload_size: u32,
    payload: T,
}

pub const INST_CLASS_ID_OFF: usize =
    std::mem::offset_of!(InstanceData<[UnsafeCell<u8>; 0]>, class_id);
pub const INST_PAYLOAD_OFF: usize =
    std::mem::offset_of!(InstanceData<[UnsafeCell<u8>; 0]>, payload);

impl InstanceData {
    pub fn payload_size_of(class: &ClassObj) -> u32 {
        class.layout().payload_size
    }

    pub const fn bytes_for(payload_size: u32) -> usize {
        INST_PAYLOAD_OFF + (payload_size as usize).div_ceil(8) * 8
    }

    /// Writes a zeroed instance into `bytes_for(payload_size)` writable bytes at `at`.
    #[inline]
    pub unsafe fn init_at(at: *mut u8, class_id: u32, payload_size: u32) -> InstanceRef {
        unsafe {
            let payload_bytes = payload_size as usize;
            let data = ptr::slice_from_raw_parts_mut(at as *mut UnsafeCell<u8>, payload_bytes)
                as *mut InstanceData;
            ptr::write(ptr::addr_of_mut!((*data).class_id), class_id);
            ptr::write(ptr::addr_of_mut!((*data).payload_size), payload_size);
            let payload_ptr = ptr::addr_of_mut!((*data).payload) as *mut u8;
            ptr::write_bytes(payload_ptr, 0, payload_bytes);
            InstanceRef(ptr::NonNull::new_unchecked(data))
        }
    }

    #[inline(always)]
    pub fn raw_payload_ptr(&self) -> *mut u8 {
        self.payload.as_ptr() as *mut u8
    }

    #[inline]
    fn layout(&self) -> Option<Rc<ClassLayout>> {
        let id = self.class_id;
        if let Some(cached) = LAYOUT_CACHE.with(|cache| {
            cache
                .borrow()
                .as_ref()
                .filter(|(cached_id, _)| *cached_id == id)
                .map(|(_, layout)| Rc::clone(layout))
        }) {
            return Some(cached);
        }
        let layout = ClassObj::find_by_id(id).map(|c| c.layout())?;
        LAYOUT_CACHE.with(|cache| *cache.borrow_mut() = Some((id, Rc::clone(&layout))));
        Some(layout)
    }

    #[inline]
    pub fn slot_count(&self) -> usize {
        self.layout().map(|l| l.field_count()).unwrap_or(0)
    }

    pub fn field_placement(&self, slot: usize) -> Option<(u32, u8)> {
        let layout = self.layout()?;
        let field = layout.get_field_by_index(slot)?;
        Some((
            field.offset,
            vn_core::layout::TypeLayout::of_field(field.kind)
                .repr
                .ic_code(),
        ))
    }

    #[inline]
    pub fn field_at(&self, slot: usize) -> Option<VmValue> {
        let layout = self.layout()?;
        let f = layout.get_field_by_index(slot)?;
        self.read_field(f)
    }

    #[inline]
    pub fn read_field_at(&self, offset: u32, tag: Option<vn_core::FieldKind>) -> Option<VmValue> {
        self.read_scalar(offset, &TypeLayout::of_field(tag))
    }

    #[inline]
    pub fn write_field_at(
        &self,
        offset: u32,
        tag: Option<vn_core::FieldKind>,
        val: VmValue,
    ) -> Result<(), &'static str> {
        self.write_scalar(offset, &TypeLayout::of_field(tag), val)
    }

    #[inline]
    pub fn set_field_at(&self, slot: usize, val: VmValue) -> bool {
        let Some(layout) = self.layout() else {
            return false;
        };
        let Some(f) = layout.get_field_by_index(slot) else {
            return false;
        };
        self.write_field(f, val).is_ok()
    }

    pub fn read_field(&self, f: &FieldLayout) -> Option<VmValue> {
        self.read_scalar(f.offset, &f.layout)
    }

    pub fn write_field(&self, f: &FieldLayout, val: VmValue) -> Result<(), &'static str> {
        self.write_scalar(f.offset, &f.layout, val)
    }

    pub fn has_gc_references(&self) -> bool {
        self.layout()
            .is_some_and(|layout| !layout.gc.slots.is_empty())
    }

    pub fn for_each_reference(&self, mut f: impl FnMut(VmValue)) {
        let Some(layout) = self.layout() else {
            return;
        };
        for slot in &layout.gc.slots {
            if let Some(v) = self.read_gc_slot(slot.offset as usize, slot.repr) {
                f(v);
            }
        }
    }
}

impl std::fmt::Debug for InstanceData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstanceData")
            .field("class_id", &self.class_id)
            .field("payload_size", &self.payload_size)
            .finish()
    }
}
