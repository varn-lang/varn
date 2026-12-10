use super::{CellVec, HeapRef, VmValue};

#[repr(C, u8)]
#[derive(Debug)]
pub enum ArrayRepr {
    Boxed(BoxedElems) = vn_core::ArrayStorage::Boxed as u8,

    I64(CellVec<i64>) = vn_core::ArrayStorage::Int as u8,

    F64(CellVec<f64>) = vn_core::ArrayStorage::Float as u8,

    Char(CellVec<char>) = vn_core::ArrayStorage::Char as u8,

    Bool(CellVec<bool>) = vn_core::ArrayStorage::Bool as u8,

    Ref(CellVec<HeapRef>) = vn_core::ArrayStorage::Ref as u8,

    I8(CellVec<i8>) = vn_core::ArrayStorage::I8 as u8,

    U8(CellVec<u8>) = vn_core::ArrayStorage::U8 as u8,

    I16(CellVec<i16>) = vn_core::ArrayStorage::I16 as u8,

    U16(CellVec<u16>) = vn_core::ArrayStorage::U16 as u8,

    I32(CellVec<i32>) = vn_core::ArrayStorage::I32 as u8,

    U32(CellVec<u32>) = vn_core::ArrayStorage::U32 as u8,

    F32(CellVec<f32>) = vn_core::ArrayStorage::F32 as u8,

    U64(CellVec<u64>) = vn_core::ArrayStorage::U64 as u8,
}

fn vec_bytes<T: Copy>(items: &CellVec<T>) -> u64 {
    (items.heap_capacity() * std::mem::size_of::<T>()) as u64
}

#[repr(C)]
#[derive(Debug)]
pub struct BoxedElems {
    pub(super) items: CellVec<VmValue>,
}

impl BoxedElems {
    #[inline(always)]
    pub fn new(items: CellVec<VmValue>) -> Self {
        Self { items }
    }

    #[inline(always)]
    pub fn as_slice(&self) -> &[VmValue] {
        &self.items
    }
}

impl std::ops::Deref for BoxedElems {
    type Target = CellVec<VmValue>;

    #[inline(always)]
    fn deref(&self) -> &CellVec<VmValue> {
        &self.items
    }
}

impl ArrayRepr {
    pub const DISC_OFF: usize = 0;

    pub const ELEMS_UNION_OFF: usize = 8;

    #[inline(always)]
    pub fn storage(&self) -> vn_core::ArrayStorage {
        use vn_core::ArrayStorage;
        match self {
            ArrayRepr::Boxed(_) => ArrayStorage::Boxed,
            ArrayRepr::I64(_) => ArrayStorage::Int,
            ArrayRepr::F64(_) => ArrayStorage::Float,
            ArrayRepr::Char(_) => ArrayStorage::Char,
            ArrayRepr::Bool(_) => ArrayStorage::Bool,
            ArrayRepr::Ref(_) => ArrayStorage::Ref,
            ArrayRepr::I8(_) => ArrayStorage::I8,
            ArrayRepr::U8(_) => ArrayStorage::U8,
            ArrayRepr::I16(_) => ArrayStorage::I16,
            ArrayRepr::U16(_) => ArrayStorage::U16,
            ArrayRepr::I32(_) => ArrayStorage::I32,
            ArrayRepr::U32(_) => ArrayStorage::U32,
            ArrayRepr::F32(_) => ArrayStorage::F32,
            ArrayRepr::U64(_) => ArrayStorage::U64,
        }
    }

    #[inline(always)]
    pub fn discriminant(&self) -> u8 {
        self.storage().bits()
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        crate::match_repr!(self, items => items.len(), boxed(boxed) => boxed.len())
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn heap_bytes(&self) -> u64 {
        crate::match_repr!(self, items => vec_bytes(items), boxed(boxed) => vec_bytes(&boxed.items))
    }
}

const _: () = {
    assert!(std::mem::align_of::<ArrayRepr>() == 8);
    assert!(ArrayRepr::ELEMS_UNION_OFF == 8);
    assert!(std::mem::size_of::<ArrayRepr>().is_multiple_of(8));
};
