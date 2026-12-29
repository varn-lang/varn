use super::cells::CellSpace;
use super::structs::{Heap, HeapInner};
use super::young::YoungGen;
use std::rc::Rc;

mod array;
mod buffer;
mod instance;
mod object;
mod string;

impl Heap {
    pub(crate) const NURSERY_OPENED_OFFSET: usize = RCBOX_PREFIX
        + std::mem::offset_of!(HeapInner, cells)
        + std::mem::offset_of!(CellSpace, opened);

    pub(crate) const NURSERY_LIMIT_OFFSET: usize = RCBOX_PREFIX
        + std::mem::offset_of!(HeapInner, young)
        + std::mem::offset_of!(YoungGen, limit);

    pub(crate) fn rcbox_ptr_for_validation(&self) -> *const u8 {
        (Rc::as_ptr(&self.inner) as *const u8).wrapping_sub(2 * std::mem::size_of::<usize>())
    }
}

pub(super) const RCBOX_PREFIX: usize = 2 * std::mem::size_of::<usize>();
