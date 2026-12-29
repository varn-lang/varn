mod alloc;
mod blocks;
mod mark;
mod native;
mod osmem;
mod stats;
mod sweep;
mod typed;

pub(crate) use blocks::Run;
pub(crate) use mark::MarkQueue;
pub(crate) use typed::{TABLE_INLINE_MAX, UNSIZED_TABLE_ENTRIES};
pub(crate) use vn_types::cell::INLINE_ARRAY_MAX;

use super::obj::HeapObj;
use blocks::{block_of, cells_span, large_layout, Block, SizeClass};
use std::alloc::{alloc_zeroed, dealloc};
use std::ptr::NonNull;
use vn_types::cell::{
    cells_per_block, class_for, CellBody, CELL_CLASSES, CELL_CLASS_LARGE, HEADER_BYTES,
    HEADER_CLASS_OFF, HEADER_KIND_OFF, HEADER_STATE_OFF, HEADER_TYPE_OFF,
};
use vn_types::HeapRef;

const MAJOR_MARK: u8 = 0x80;
const MINOR_MARK: u8 = 0x40;
const TRACED: u8 = 0x20;
const NEEDS_DROP: u8 = vn_types::cell::STATE_NEEDS_DROP;
const SIDE_TABLE: u8 = vn_types::cell::STATE_SIDE_TABLE;
pub(crate) const STATE_MASK: u8 = 0x07;

const _: () = assert!(HEADER_BYTES == 8);
const _: () = assert!(HEADER_BYTES == std::mem::size_of::<ObjHeader>());
const _: () = assert!(HEADER_STATE_OFF == std::mem::offset_of!(ObjHeader, state));
const _: () = assert!(HEADER_KIND_OFF == std::mem::offset_of!(ObjHeader, kind));
const _: () = assert!(HEADER_CLASS_OFF == std::mem::offset_of!(ObjHeader, class));
const _: () = assert!(HEADER_TYPE_OFF == std::mem::offset_of!(ObjHeader, type_id));

#[repr(C)]
pub(in crate::heap) struct ObjHeader {
    pub(in crate::heap) state: u8,
    pub(in crate::heap) kind: u8,
    pub(in crate::heap) class: u8,
    pub(in crate::heap) _pad: u8,
    pub(in crate::heap) type_id: u32,
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SlotState {
    Free = 0,
    Old = 1,
    Remembered = 2,
    Young = 3,
    Survivor = 4,
}

impl SlotState {
    #[inline(always)]
    fn from_byte(b: u8) -> Self {
        match b & STATE_MASK {
            1 => Self::Old,
            2 => Self::Remembered,
            3 => Self::Young,
            4 => Self::Survivor,
            _ => Self::Free,
        }
    }
}

#[inline(always)]
fn has_references(r: HeapRef) -> bool {
    match CellBody::of(header(r).kind) {
        CellBody::Instance => instance_at(r).has_gc_references(),
        CellBody::Variant => variant_at(r).slots().iter().any(|v| v.is_heap()),
        CellBody::Object => unsafe { &*body::<HeapObj>(r) }.may_hold_references(),
    }
}

#[inline(always)]
pub(in crate::heap) fn instance_at(r: HeapRef) -> vn_types::value::InstanceRef {
    debug_assert_eq!(CellBody::of(header(r).kind), CellBody::Instance);
    unsafe { vn_types::value::InstanceRef::from_data_ptr(body::<u8>(r)) }
}

#[inline(always)]
pub(in crate::heap) fn variant_at(r: HeapRef) -> vn_types::value::VariantRef {
    debug_assert_eq!(CellBody::of(header(r).kind), CellBody::Variant);
    unsafe { vn_types::value::VariantRef::from_data_ptr(body::<u8>(r)) }
}

#[inline(always)]
pub(in crate::heap) fn header<'a>(r: HeapRef) -> &'a mut ObjHeader {
    unsafe { &mut *r.as_ptr::<ObjHeader>() }
}

#[inline(always)]
pub(in crate::heap) fn body<T>(r: HeapRef) -> *mut T {
    (r.addr() as usize + HEADER_BYTES) as *mut T
}

#[inline(always)]
fn set_age(r: HeapRef, age: SlotState) {
    let h = header(r);
    h.state = (h.state & !(STATE_MASK | MINOR_MARK)) | age as u8;
}

#[inline(always)]
fn block_ref(block: NonNull<Block>) -> &'static Block {
    unsafe { &*block.as_ptr() }
}

#[inline(always)]
fn block_ref_mut(block: NonNull<Block>) -> &'static mut Block {
    unsafe { &mut *block.as_ptr() }
}

pub(crate) struct CellSpace {
    pub(crate) classes: [SizeClass; CELL_CLASSES.len()],
    pub(crate) opened: u64,
    pub(crate) run_cells: Option<usize>,
    pub(in crate::heap) runs: Vec<Run>,
    pub(in crate::heap) large_born: Vec<HeapRef>,
    dirty: Vec<Vec<NonNull<Block>>>,
    reusable: Vec<Vec<NonNull<Block>>>,
    dirty_count: usize,
    empty_blocks: usize,
    large: std::collections::BTreeMap<u64, usize>,
    pub(crate) native: bool,
    pub(in crate::heap) native_roots: Vec<HeapRef>,
    native_args: *const native::NativeArgs,
    pub(crate) old_births: u64,
    pub(crate) old_bytes: u64,
    pub(crate) nursery_bytes: u64,
    pub(crate) swept_freed: u64,
    pub(crate) check_allocs: bool,
    pub(crate) abandon_objects: bool,
}

impl Default for CellSpace {
    fn default() -> Self {
        Self {
            classes: std::array::from_fn(|_| SizeClass::new()),
            opened: 0,
            run_cells: None,
            runs: Vec::new(),
            large_born: Vec::new(),
            dirty: CELL_CLASSES.iter().map(|_| Vec::new()).collect(),
            reusable: CELL_CLASSES.iter().map(|_| Vec::new()).collect(),
            dirty_count: 0,
            empty_blocks: 0,
            large: std::collections::BTreeMap::new(),
            native: false,
            native_roots: Vec::new(),
            native_args: std::ptr::null(),
            old_births: 0,
            old_bytes: 0,
            nursery_bytes: 0,
            swept_freed: 0,
            check_allocs: false,
            abandon_objects: false,
        }
    }
}

impl CellSpace {
    #[inline(always)]
    pub(crate) fn get(&self, r: HeapRef) -> &HeapObj {
        debug_assert_ne!(self.state(r), SlotState::Free, "reference to a freed cell");
        debug_assert_eq!(
            self.body_of(r),
            CellBody::Object,
            "an instance or a variant has no HeapObj; use instance() or variant()"
        );
        unsafe { &*body::<HeapObj>(r) }
    }

    #[inline(always)]
    pub(crate) fn get_mut(&mut self, r: HeapRef) -> &mut HeapObj {
        debug_assert_ne!(self.state(r), SlotState::Free, "reference to a freed cell");
        debug_assert_eq!(
            self.body_of(r),
            CellBody::Object,
            "an instance or a variant has no HeapObj; use instance() or variant()"
        );
        unsafe { &mut *body::<HeapObj>(r) }
    }

    #[inline(always)]
    pub(crate) fn state(&self, r: HeapRef) -> SlotState {
        SlotState::from_byte(header(r).state)
    }

    #[inline(always)]
    pub(crate) fn header_kind(&self, r: HeapRef) -> u8 {
        header(r).kind
    }

    #[inline(always)]
    pub(crate) fn body_of(&self, r: HeapRef) -> CellBody {
        CellBody::of(header(r).kind)
    }

    #[inline(always)]
    pub(crate) fn set_state(&mut self, r: HeapRef, state: SlotState) {
        let h = header(r);
        h.state = (h.state & !STATE_MASK) | state as u8;
    }

    #[inline(always)]
    pub(crate) fn cell_bytes(&self, r: HeapRef) -> u64 {
        let h = header(r);
        if h.class == CELL_CLASS_LARGE {
            self.large.get(&r.addr()).map_or(0, |&bytes| bytes as u64)
        } else {
            CELL_CLASSES[h.class as usize] as u64
        }
    }

    #[inline(always)]
    pub(crate) fn type_id(&self, r: HeapRef) -> u32 {
        header(r).type_id
    }

    #[inline(always)]
    pub(crate) fn set_type_id(&self, r: HeapRef, type_id: u32) {
        header(r).type_id = type_id;
    }

    #[inline(always)]
    pub(crate) fn has_side_entry(&self, r: HeapRef) -> bool {
        header(r).state & SIDE_TABLE != 0
    }
}
