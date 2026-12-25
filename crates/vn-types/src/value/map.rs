use super::ordered::{OrderedTable, TableLayout};
use crate::vm_value::VmValue;
use std::cell::UnsafeCell;
use std::ptr::NonNull;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MapKey(pub VmValue);

impl std::hash::Hash for MapKey {
    #[inline(always)]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

pub type ValueMap = OrderedTable<VmValue>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValueSet(OrderedTable<()>);

impl ValueSet {
    pub const fn entry_bytes() -> usize {
        OrderedTable::<()>::entry_bytes()
    }

    /// Empty set over `cap` caller-owned entry slots; the set never frees them.
    #[inline(always)]
    pub unsafe fn inline(data: *mut u8, cap: usize) -> Self {
        Self(unsafe { OrderedTable::inline(data, cap) })
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self(OrderedTable::with_capacity(cap))
    }

    pub const LEN_OFF: usize = std::mem::offset_of!(Self, 0) + OrderedTable::<()>::LEN_OFF;
    pub const LAYOUT: TableLayout = {
        let start = std::mem::offset_of!(Self, 0);
        let table = OrderedTable::<()>::LAYOUT;
        TableLayout {
            entries_ptr: start + table.entries_ptr,
            entries_len: start + table.entries_len,
            slots_ptr: start + table.slots_ptr,
            slots_len: start + table.slots_len,
            entry_bytes: table.entry_bytes,
            key: table.key,
        }
    };

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[inline]
    pub fn contains(&self, key: &MapKey) -> bool {
        self.0.contains_key(key)
    }

    #[inline]
    pub fn insert(&mut self, key: MapKey) -> bool {
        self.0.insert(key, ()).is_none()
    }

    #[inline]
    pub fn remove(&mut self, key: &MapKey) -> bool {
        self.0.remove(key).is_some()
    }

    pub fn clear(&mut self) {
        self.0.clear()
    }

    #[inline]
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &MapKey> + '_ {
        self.0.keys()
    }

    pub fn heap_bytes(&self) -> u64 {
        self.0.heap_bytes()
    }
}

pub struct CellTable<T>(NonNull<UnsafeCell<T>>);

pub type MapRef = CellTable<ValueMap>;
pub type SetRef = CellTable<ValueSet>;

impl<T> Clone for CellTable<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for CellTable<T> {}

impl<T> CellTable<T> {
    /// Writes `table` into caller-owned writable storage and takes it over.
    #[inline(always)]
    pub unsafe fn init_at(at: *mut T, table: T) -> Self {
        unsafe {
            std::ptr::write(at, table);
            Self(NonNull::new_unchecked(at as *mut UnsafeCell<T>))
        }
    }

    /// Drops the table in place. The caller guarantees no live borrows and no
    /// further use of this or any copy of the reference.
    pub unsafe fn drop_at(self) {
        unsafe { std::ptr::drop_in_place(self.0.as_ptr()) };
    }

    /// Shared borrow of cell-owned contents. The heap is single-threaded and
    /// every borrow taken here is transient; no `&mut` access overlaps it.
    #[inline(always)]
    pub fn read(&self) -> &T {
        unsafe { &*(*self.0.as_ptr()).get() }
    }

    #[inline(always)]
    #[allow(clippy::mut_from_ref)]
    pub fn write(&self) -> &mut T {
        unsafe { &mut *(*self.0.as_ptr()).get() }
    }
}

impl<T> PartialEq for CellTable<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Eq for CellTable<T> {}

impl<T> std::hash::Hash for CellTable<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

impl<T> std::fmt::Debug for CellTable<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CellTable({:p})", self.0)
    }
}
