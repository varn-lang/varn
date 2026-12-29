use std::cell::UnsafeCell;
use std::ptr::NonNull;

use super::packed::for_storage;
use super::{ArrayRepr, BoxedElems, CellVec, Packed, VmValue};
use vn_core::ArrayStorage;

#[derive(Clone, Copy, Debug)]
pub struct VmArray(NonNull<UnsafeCell<ArrayRepr>>);

impl ArrayRepr {
    #[inline(always)]
    pub fn boxed(items: Vec<VmValue>) -> Self {
        ArrayRepr::Boxed(0, BoxedElems::new(CellVec::from_vec(items)))
    }

    pub fn infer_storage(items: &[VmValue]) -> ArrayStorage {
        let Some(&first) = items.first() else {
            return ArrayStorage::Boxed;
        };
        if items.iter().any(|v| v.type_bits() != 0) {
            ArrayStorage::Boxed
        } else if first.is_int() && items.iter().all(|v| v.is_int()) {
            ArrayStorage::Int
        } else if first.is_u64() && items.iter().all(|v| v.is_u64()) {
            ArrayStorage::U64
        } else if first.kind() == super::KIND_FLOAT
            && items.iter().all(|v| v.kind() == super::KIND_FLOAT)
        {
            ArrayStorage::Float
        } else if first.is_f32() && items.iter().all(|v| v.is_f32()) {
            ArrayStorage::F32
        } else if first.is_char() && items.iter().all(|v| v.as_char().is_some()) {
            ArrayStorage::Char
        } else if first.is_bool() && items.iter().all(|v| v.is_bool()) {
            ArrayStorage::Bool
        } else if items.iter().all(|v| v.is_heap() && !v.is_heap_text()) {
            ArrayStorage::Ref
        } else {
            ArrayStorage::Boxed
        }
    }

    pub fn effective_storage(storage: ArrayStorage, items: &[VmValue]) -> ArrayStorage {
        for_storage!(
            storage,
            Elem => if items.iter().all(|v| <Elem as Packed>::pack(*v).is_some()) {
                storage
            } else {
                ArrayStorage::Boxed
            },
            boxed => ArrayStorage::Boxed,
        )
    }

    pub fn inferred(items: Vec<VmValue>) -> Self {
        Self::from_storage_owned(Self::infer_storage(&items), items)
    }

    pub fn from_storage_owned(storage: ArrayStorage, items: Vec<VmValue>) -> Self {
        for_storage!(
            Self::effective_storage(storage, &items),
            Elem => <Elem as Packed>::wrap(
                items.iter().filter_map(|v| <Elem as Packed>::pack(*v)).collect(),
            ),
            boxed => Self::boxed(items),
        )
    }

    /// Fills `cap` slots at `data` from `items` following `storage`. The caller
    /// guarantees `cap` writable slots; every item matches `storage`.
    #[inline(always)]
    pub unsafe fn write_inline(
        storage: ArrayStorage,
        items: &[VmValue],
        data: *mut u8,
        cap: usize,
    ) -> Self {
        let len = items.len();
        for_storage!(
            storage,
            Elem => {
                let ptr = data as *mut Elem;
                for (at, v) in items.iter().enumerate() {
                    let packed = <Elem as Packed>::pack(*v).expect("item matches its storage");
                    unsafe { ptr.add(at).write(packed) };
                }
                <Elem as Packed>::wrap(unsafe { CellVec::inline(ptr, len, cap) })
            },
            boxed => {
                let ptr = data as *mut VmValue;
                unsafe { std::ptr::copy_nonoverlapping(items.as_ptr(), ptr, len) };
                ArrayRepr::Boxed(0, BoxedElems::new(unsafe { CellVec::inline(ptr, len, cap) }))
            },
        )
    }
}

impl VmArray {
    /// Writes `repr` into caller-owned writable storage and takes it over.
    #[inline(always)]
    pub unsafe fn init_at(at: *mut ArrayRepr, repr: ArrayRepr) -> Self {
        unsafe {
            std::ptr::write(at, repr);
            Self(NonNull::new_unchecked(at as *mut UnsafeCell<ArrayRepr>))
        }
    }

    /// Drops the repr in place. The caller guarantees no live borrows and no
    /// further use of this or any copy of the reference.
    pub unsafe fn drop_at(self) {
        unsafe { std::ptr::drop_in_place(self.0.as_ptr()) };
    }

    #[inline(always)]
    pub fn repr(&self) -> &ArrayRepr {
        unsafe { &*(*self.0.as_ptr()).get() }
    }

    #[inline(always)]
    #[allow(clippy::mut_from_ref)]
    pub(super) fn repr_mut(&self) -> &mut ArrayRepr {
        unsafe { &mut *(*self.0.as_ptr()).get() }
    }

    #[inline(always)]
    pub fn discriminant(&self) -> u8 {
        self.repr().discriminant()
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.repr().len()
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.repr().is_empty()
    }
}

impl PartialEq for VmArray {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for VmArray {}

impl std::hash::Hash for VmArray {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.as_ptr().hash(state);
    }
}
