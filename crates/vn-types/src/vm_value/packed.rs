use super::{ArrayRepr, CellVec, HeapRef, VmValue};
use vn_core::{IntKind, NumKind};

pub const NARROW_TYPES: [NumKind; 8] = [
    NumKind::Int(IntKind::I8),
    NumKind::Int(IntKind::I16),
    NumKind::Int(IntKind::I32),
    NumKind::Int(IntKind::U8),
    NumKind::Int(IntKind::U16),
    NumKind::Int(IntKind::U32),
    NumKind::Int(IntKind::U64),
    NumKind::Float(vn_core::FloatKind::F32),
];

const I8_TYPE: u32 = 1;
const I16_TYPE: u32 = 2;
const I32_TYPE: u32 = 3;
const U8_TYPE: u32 = 4;
const U16_TYPE: u32 = 5;
const U32_TYPE: u32 = 6;
const U64_TYPE: u32 = 7;
const F32_TYPE: u32 = 8;

pub trait Packed: Copy {
    fn pack(value: VmValue) -> Option<Self>;

    fn unpack(self) -> VmValue;

    fn wrap(items: CellVec<Self>) -> ArrayRepr;

    fn items_mut(repr: &mut ArrayRepr) -> Option<&mut CellVec<Self>>;
}

impl Packed for i64 {
    #[inline(always)]
    fn pack(value: VmValue) -> Option<Self> {
        (value.is_int() && value.type_bits() == 0).then(|| value.as_int())
    }

    #[inline(always)]
    fn unpack(self) -> VmValue {
        VmValue::from_int(self)
    }

    #[inline(always)]
    fn wrap(items: CellVec<Self>) -> ArrayRepr {
        ArrayRepr::I64(0, items)
    }

    #[inline(always)]
    fn items_mut(repr: &mut ArrayRepr) -> Option<&mut CellVec<Self>> {
        if let ArrayRepr::I64(_, items) = repr {
            Some(items)
        } else {
            None
        }
    }
}

impl Packed for u64 {
    #[inline(always)]
    fn pack(value: VmValue) -> Option<Self> {
        (value.is_u64() && matches!(value.type_bits(), 0 | U64_TYPE)).then(|| value.as_u64())
    }

    #[inline(always)]
    fn unpack(self) -> VmValue {
        VmValue::from_u64(self).with_type(U64_TYPE)
    }

    #[inline(always)]
    fn wrap(items: CellVec<Self>) -> ArrayRepr {
        ArrayRepr::U64(0, items)
    }

    #[inline(always)]
    fn items_mut(repr: &mut ArrayRepr) -> Option<&mut CellVec<Self>> {
        if let ArrayRepr::U64(_, items) = repr {
            Some(items)
        } else {
            None
        }
    }
}

impl Packed for f64 {
    #[inline(always)]
    fn pack(value: VmValue) -> Option<Self> {
        (value.kind() == super::KIND_FLOAT && value.type_bits() == 0).then(|| value.as_f64())
    }

    #[inline(always)]
    fn unpack(self) -> VmValue {
        VmValue::from_f64(self)
    }

    #[inline(always)]
    fn wrap(items: CellVec<Self>) -> ArrayRepr {
        ArrayRepr::F64(0, items)
    }

    #[inline(always)]
    fn items_mut(repr: &mut ArrayRepr) -> Option<&mut CellVec<Self>> {
        if let ArrayRepr::F64(_, items) = repr {
            Some(items)
        } else {
            None
        }
    }
}

impl Packed for f32 {
    #[inline(always)]
    fn pack(value: VmValue) -> Option<Self> {
        (value.is_f32() && matches!(value.type_bits(), 0 | F32_TYPE)).then(|| value.as_f64() as f32)
    }

    #[inline(always)]
    fn unpack(self) -> VmValue {
        VmValue::from_f32(self).with_type(F32_TYPE)
    }

    #[inline(always)]
    fn wrap(items: CellVec<Self>) -> ArrayRepr {
        ArrayRepr::F32(0, items)
    }

    #[inline(always)]
    fn items_mut(repr: &mut ArrayRepr) -> Option<&mut CellVec<Self>> {
        if let ArrayRepr::F32(_, items) = repr {
            Some(items)
        } else {
            None
        }
    }
}

impl Packed for char {
    #[inline(always)]
    fn pack(value: VmValue) -> Option<Self> {
        if value.type_bits() == 0 {
            value.as_char()
        } else {
            None
        }
    }

    #[inline(always)]
    fn unpack(self) -> VmValue {
        VmValue::from_char(self)
    }

    #[inline(always)]
    fn wrap(items: CellVec<Self>) -> ArrayRepr {
        ArrayRepr::Char(0, items)
    }

    #[inline(always)]
    fn items_mut(repr: &mut ArrayRepr) -> Option<&mut CellVec<Self>> {
        if let ArrayRepr::Char(_, items) = repr {
            Some(items)
        } else {
            None
        }
    }
}

impl Packed for bool {
    #[inline(always)]
    fn pack(value: VmValue) -> Option<Self> {
        (value.is_bool() && value.type_bits() == 0).then(|| value.as_bool())
    }

    #[inline(always)]
    fn unpack(self) -> VmValue {
        VmValue::from_bool(self)
    }

    #[inline(always)]
    fn wrap(items: CellVec<Self>) -> ArrayRepr {
        ArrayRepr::Bool(0, items)
    }

    #[inline(always)]
    fn items_mut(repr: &mut ArrayRepr) -> Option<&mut CellVec<Self>> {
        if let ArrayRepr::Bool(_, items) = repr {
            Some(items)
        } else {
            None
        }
    }
}

impl Packed for HeapRef {
    #[inline(always)]
    fn pack(value: VmValue) -> Option<Self> {
        value.is_heap().then(|| value.as_heap())
    }

    #[inline(always)]
    fn unpack(self) -> VmValue {
        VmValue::from_heap(self)
    }

    #[inline(always)]
    fn wrap(items: CellVec<Self>) -> ArrayRepr {
        ArrayRepr::Ref(0, items)
    }

    #[inline(always)]
    fn items_mut(repr: &mut ArrayRepr) -> Option<&mut CellVec<Self>> {
        if let ArrayRepr::Ref(_, items) = repr {
            Some(items)
        } else {
            None
        }
    }
}

macro_rules! narrow_int {
    ($($ty:ty => $variant:ident, $id:path),* $(,)?) => {$(
        impl Packed for $ty {
            #[inline(always)]
            fn pack(value: VmValue) -> Option<Self> {
                (value.is_int() && matches!(value.type_bits(), 0 | $id))
                    .then(|| value.as_int())
                    .and_then(|wide| <$ty>::try_from(wide).ok())
            }

            #[inline(always)]
            fn unpack(self) -> VmValue {
                VmValue::from_int(i64::from(self)).with_type($id)
            }

            #[inline(always)]
            fn wrap(items: CellVec<Self>) -> ArrayRepr {
                ArrayRepr::$variant(0, items)
            }

            #[inline(always)]
            fn items_mut(repr: &mut ArrayRepr) -> Option<&mut CellVec<Self>> {
                if let ArrayRepr::$variant(_, items) = repr {
                    Some(items)
                } else {
                    None
                }
            }
        }
    )*};
}

narrow_int!(
    i8 => I8, I8_TYPE,
    u8 => U8, U8_TYPE,
    i16 => I16, I16_TYPE,
    u16 => U16, U16_TYPE,
    i32 => I32, I32_TYPE,
    u32 => U32, U32_TYPE,
);

#[macro_export]
macro_rules! match_repr {
    ($repr:expr, $items:ident => $typed:expr, boxed($boxed:ident) => $generic:expr $(,)?) => {
        $crate::match_repr!($repr, (_element, $items) => $typed, boxed($boxed) => $generic)
    };
    (
        $repr:expr,
        ($element:ident, $items:ident) => $typed:expr,
        boxed($boxed:ident) => $generic:expr $(,)?
    ) => {
        match $repr {
            $crate::vm_value::ArrayRepr::Boxed(_, $boxed) => $generic,
            $crate::vm_value::ArrayRepr::I64($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::F64($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::Char($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::Bool($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::Ref($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::I8($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::U8($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::I16($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::U16($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::I32($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::U32($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::F32($element, $items) => $typed,
            $crate::vm_value::ArrayRepr::U64($element, $items) => $typed,
        }
    };
}

macro_rules! for_storage {
    ($storage:expr, $elem:ident => $typed:expr, boxed => $generic:expr $(,)?) => {{
        macro_rules! arm {
            ($ty:ty) => {{
                type $elem = $ty;
                $typed
            }};
        }
        match $storage {
            vn_core::ArrayStorage::Boxed => $generic,
            vn_core::ArrayStorage::Int => arm!(i64),
            vn_core::ArrayStorage::Float => arm!(f64),
            vn_core::ArrayStorage::Char => arm!(char),
            vn_core::ArrayStorage::Bool => arm!(bool),
            vn_core::ArrayStorage::Ref => arm!($crate::vm_value::HeapRef),
            vn_core::ArrayStorage::I8 => arm!(i8),
            vn_core::ArrayStorage::U8 => arm!(u8),
            vn_core::ArrayStorage::I16 => arm!(i16),
            vn_core::ArrayStorage::U16 => arm!(u16),
            vn_core::ArrayStorage::I32 => arm!(i32),
            vn_core::ArrayStorage::U32 => arm!(u32),
            vn_core::ArrayStorage::F32 => arm!(f32),
            vn_core::ArrayStorage::U64 => arm!(u64),
        }
    }};
}

pub(super) use for_storage;
