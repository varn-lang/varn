use crate::{FloatKind, IntKind, NumKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum ArrayStorage {
    Boxed = 0,
    Int = 1,
    Float = 2,
    Char = 3,
    Bool = 4,
    Ref = 5,
    I8 = 6,
    U8 = 7,
    I16 = 8,
    U16 = 9,
    I32 = 10,
    U32 = 11,
    F32 = 12,
    U64 = 13,
}

impl ArrayStorage {
    pub const ALL: [Self; 14] = [
        Self::Boxed,
        Self::Int,
        Self::Float,
        Self::Char,
        Self::Bool,
        Self::Ref,
        Self::I8,
        Self::U8,
        Self::I16,
        Self::U16,
        Self::I32,
        Self::U32,
        Self::F32,
        Self::U64,
    ];

    pub const fn bits(self) -> u8 {
        self as u8
    }

    pub fn from_bits(bits: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|storage| storage.bits() == bits)
    }

    pub const fn of_num(kind: NumKind) -> Self {
        match kind {
            NumKind::Int(IntKind::I8) => Self::I8,
            NumKind::Int(IntKind::U8) => Self::U8,
            NumKind::Int(IntKind::I16) => Self::I16,
            NumKind::Int(IntKind::U16) => Self::U16,
            NumKind::Int(IntKind::I32) => Self::I32,
            NumKind::Int(IntKind::U32) => Self::U32,
            NumKind::Int(IntKind::I64) => Self::Int,
            NumKind::Int(IntKind::U64) => Self::U64,
            NumKind::Float(FloatKind::F32) => Self::F32,
            NumKind::Float(FloatKind::F64) => Self::Float,
        }
    }

    pub const fn is_narrow(self) -> bool {
        match self {
            Self::I8 | Self::U8 | Self::I16 | Self::U16 | Self::I32 | Self::U32 | Self::F32 => true,
            Self::Boxed
            | Self::Int
            | Self::U64
            | Self::Float
            | Self::Char
            | Self::Bool
            | Self::Ref => false,
        }
    }

    pub const fn widened(self) -> Self {
        match self {
            Self::I8 | Self::U8 | Self::I16 | Self::U16 | Self::I32 | Self::U32 => Self::Int,
            Self::F32 => Self::Float,
            Self::Boxed
            | Self::Int
            | Self::U64
            | Self::Float
            | Self::Char
            | Self::Bool
            | Self::Ref => self,
        }
    }

    pub const fn elem_shift(self) -> u8 {
        match self {
            Self::Bool | Self::I8 | Self::U8 => 0,
            Self::I16 | Self::U16 => 1,
            Self::Char | Self::I32 | Self::U32 | Self::F32 => 2,
            Self::Int | Self::U64 | Self::Float | Self::Ref => 3,
            Self::Boxed => 4,
        }
    }

    pub const fn elem_bytes(self) -> usize {
        1 << self.elem_shift()
    }

    pub const fn stores_without_barrier(self) -> bool {
        match self {
            Self::Int
            | Self::Float
            | Self::Char
            | Self::Bool
            | Self::I8
            | Self::U8
            | Self::I16
            | Self::U16
            | Self::I32
            | Self::U32
            | Self::F32
            | Self::U64 => true,
            Self::Ref | Self::Boxed => false,
        }
    }
}
