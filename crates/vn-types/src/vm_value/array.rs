use super::{CellVec, HeapRef, VmValue};

#[repr(u8)]
#[derive(Debug)]
pub enum ArrayRepr {
    Boxed(u32, BoxedElems) = vn_core::ArrayStorage::Boxed as u8,

    I64(u32, CellVec<i64>) = vn_core::ArrayStorage::Int as u8,

    F64(u32, CellVec<f64>) = vn_core::ArrayStorage::Float as u8,

    Char(u32, CellVec<char>) = vn_core::ArrayStorage::Char as u8,

    Bool(u32, CellVec<bool>) = vn_core::ArrayStorage::Bool as u8,

    Ref(u32, CellVec<HeapRef>) = vn_core::ArrayStorage::Ref as u8,

    I8(u32, CellVec<i8>) = vn_core::ArrayStorage::I8 as u8,

    U8(u32, CellVec<u8>) = vn_core::ArrayStorage::U8 as u8,

    I16(u32, CellVec<i16>) = vn_core::ArrayStorage::I16 as u8,

    U16(u32, CellVec<u16>) = vn_core::ArrayStorage::U16 as u8,

    I32(u32, CellVec<i32>) = vn_core::ArrayStorage::I32 as u8,

    U32(u32, CellVec<u32>) = vn_core::ArrayStorage::U32 as u8,

    F32(u32, CellVec<f32>) = vn_core::ArrayStorage::F32 as u8,

    U64(u32, CellVec<u64>) = vn_core::ArrayStorage::U64 as u8,
}

macro_rules! for_every {
    ($repr:expr, $element:ident => $body:expr) => {
        match $repr {
            ArrayRepr::Boxed($element, _) => $body,
            ArrayRepr::I64($element, _) => $body,
            ArrayRepr::F64($element, _) => $body,
            ArrayRepr::Char($element, _) => $body,
            ArrayRepr::Bool($element, _) => $body,
            ArrayRepr::Ref($element, _) => $body,
            ArrayRepr::I8($element, _) => $body,
            ArrayRepr::U8($element, _) => $body,
            ArrayRepr::I16($element, _) => $body,
            ArrayRepr::U16($element, _) => $body,
            ArrayRepr::I32($element, _) => $body,
            ArrayRepr::U32($element, _) => $body,
            ArrayRepr::F32($element, _) => $body,
            ArrayRepr::U64($element, _) => $body,
        }
    };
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

    pub const ELEMENT_OFF: usize = 4;

    pub const ELEMS_UNION_OFF: usize = 8;

    #[inline(always)]
    pub fn storage(&self) -> vn_core::ArrayStorage {
        use vn_core::ArrayStorage;
        match self {
            ArrayRepr::Boxed(..) => ArrayStorage::Boxed,
            ArrayRepr::I64(..) => ArrayStorage::Int,
            ArrayRepr::F64(..) => ArrayStorage::Float,
            ArrayRepr::Char(..) => ArrayStorage::Char,
            ArrayRepr::Bool(..) => ArrayStorage::Bool,
            ArrayRepr::Ref(..) => ArrayStorage::Ref,
            ArrayRepr::I8(..) => ArrayStorage::I8,
            ArrayRepr::U8(..) => ArrayStorage::U8,
            ArrayRepr::I16(..) => ArrayStorage::I16,
            ArrayRepr::U16(..) => ArrayStorage::U16,
            ArrayRepr::I32(..) => ArrayStorage::I32,
            ArrayRepr::U32(..) => ArrayStorage::U32,
            ArrayRepr::F32(..) => ArrayStorage::F32,
            ArrayRepr::U64(..) => ArrayStorage::U64,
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

    #[inline(always)]
    pub fn element(&self) -> u32 {
        for_every!(self, element => *element)
    }

    #[inline(always)]
    pub fn remember_element(&mut self, id: u32) {
        for_every!(self, element => *element = id);
    }

    pub fn heap_bytes(&self) -> u64 {
        crate::match_repr!(self, items => vec_bytes(items), boxed(boxed) => vec_bytes(&boxed.items))
    }
}

const _: () = {
    assert!(std::mem::align_of::<ArrayRepr>() == 8);
    assert!(ArrayRepr::ELEMS_UNION_OFF == 8);
    assert!(std::mem::size_of::<ArrayRepr>() == 32);
};
