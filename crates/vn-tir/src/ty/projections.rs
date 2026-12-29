use super::{BackendTy, DynReason};

impl BackendTy {
    pub const fn array_element(self) -> Option<super::TyId> {
        match self {
            Self::Array(element, _) => Some(element),
            Self::Literal(_)
            | Self::Unique(..)
            | Self::Num(_)
            | Self::Bool
            | Self::Char
            | Self::Str
            | Self::Bytes
            | Self::Decimal
            | Self::BigInt
            | Self::Map(..)
            | Self::Set(_)
            | Self::Range(_)
            | Self::ClassObject(_)
            | Self::GeneratorCursor(_)
            | Self::AsyncGeneratorCursor(_)
            | Self::Task(_)
            | Self::TaskHandle(_)
            | Self::Tuple(_)
            | Self::Class(..)
            | Self::Record(_)
            | Self::Enum(..)
            | Self::Fn(_)
            | Self::Nullable(_)
            | Self::Void
            | Self::Never
            | Self::Dynamic(_) => None,
        }
    }

    pub const fn map_entry(self) -> Option<(super::TyId, super::TyId)> {
        match self {
            Self::Map(key, value) => Some((key, value)),
            Self::Literal(_)
            | Self::Unique(..)
            | Self::Num(_)
            | Self::Bool
            | Self::Char
            | Self::Str
            | Self::Bytes
            | Self::Decimal
            | Self::BigInt
            | Self::Array(..)
            | Self::Set(_)
            | Self::Range(_)
            | Self::ClassObject(_)
            | Self::GeneratorCursor(_)
            | Self::AsyncGeneratorCursor(_)
            | Self::Task(_)
            | Self::TaskHandle(_)
            | Self::Tuple(_)
            | Self::Class(..)
            | Self::Record(_)
            | Self::Enum(..)
            | Self::Fn(_)
            | Self::Nullable(_)
            | Self::Void
            | Self::Never
            | Self::Dynamic(_) => None,
        }
    }

    pub const fn tuple_list(self) -> Option<super::TyListId> {
        match self {
            Self::Tuple(list) => Some(list),
            Self::Literal(_)
            | Self::Unique(..)
            | Self::Num(_)
            | Self::Bool
            | Self::Char
            | Self::Str
            | Self::Bytes
            | Self::Decimal
            | Self::BigInt
            | Self::Array(..)
            | Self::Map(..)
            | Self::Set(_)
            | Self::Range(_)
            | Self::ClassObject(_)
            | Self::GeneratorCursor(_)
            | Self::AsyncGeneratorCursor(_)
            | Self::Task(_)
            | Self::TaskHandle(_)
            | Self::Class(..)
            | Self::Record(_)
            | Self::Enum(..)
            | Self::Fn(_)
            | Self::Nullable(_)
            | Self::Void
            | Self::Never
            | Self::Dynamic(_) => None,
        }
    }

    pub const fn dynamic_reason(self) -> Option<DynReason> {
        match self {
            Self::Dynamic(reason) => Some(reason),
            Self::Literal(_)
            | Self::Unique(..)
            | Self::Num(_)
            | Self::Bool
            | Self::Char
            | Self::Str
            | Self::Bytes
            | Self::Decimal
            | Self::BigInt
            | Self::Array(..)
            | Self::Map(..)
            | Self::Set(_)
            | Self::Range(_)
            | Self::ClassObject(_)
            | Self::GeneratorCursor(_)
            | Self::AsyncGeneratorCursor(_)
            | Self::Task(_)
            | Self::TaskHandle(_)
            | Self::Tuple(_)
            | Self::Class(..)
            | Self::Record(_)
            | Self::Enum(..)
            | Self::Fn(_)
            | Self::Nullable(_)
            | Self::Void
            | Self::Never => None,
        }
    }

    pub const fn admits_null(self) -> bool {
        match self {
            Self::Nullable(_) => true,
            Self::Dynamic(_) => true,
            Self::Literal(_)
            | Self::Unique(..)
            | Self::Num(_)
            | Self::Bool
            | Self::Char
            | Self::Str
            | Self::Bytes
            | Self::Decimal
            | Self::BigInt
            | Self::Array(..)
            | Self::Map(..)
            | Self::Set(_)
            | Self::Range(_)
            | Self::ClassObject(_)
            | Self::GeneratorCursor(_)
            | Self::AsyncGeneratorCursor(_)
            | Self::Task(_)
            | Self::TaskHandle(_)
            | Self::Tuple(_)
            | Self::Class(..)
            | Self::Record(_)
            | Self::Enum(..)
            | Self::Fn(_)
            | Self::Void
            | Self::Never => false,
        }
    }

    pub fn indexed_element(self) -> Option<super::TyId> {
        self.array_element()
            .or_else(|| self.map_entry().map(|(_, value)| value))
    }

    pub fn as_variant_of(self, id: super::EnumId) -> Self {
        let held = self.representation();
        if held.enum_id() == Some(id) {
            held
        } else {
            Self::enumeration(id)
        }
    }

    pub const fn class_id(self) -> Option<super::ClassId> {
        match self {
            Self::Class(id, _) => Some(id),
            Self::Literal(_)
            | Self::Unique(..)
            | Self::Num(_)
            | Self::Bool
            | Self::Char
            | Self::Str
            | Self::Bytes
            | Self::Decimal
            | Self::BigInt
            | Self::Array(..)
            | Self::Map(..)
            | Self::Set(_)
            | Self::Range(_)
            | Self::ClassObject(_)
            | Self::GeneratorCursor(_)
            | Self::AsyncGeneratorCursor(_)
            | Self::Task(_)
            | Self::TaskHandle(_)
            | Self::Tuple(_)
            | Self::Enum(..)
            | Self::Record(_)
            | Self::Fn(_)
            | Self::Nullable(_)
            | Self::Void
            | Self::Never
            | Self::Dynamic(_) => None,
        }
    }

    pub const fn enum_id(self) -> Option<super::EnumId> {
        match self {
            Self::Enum(id, _) => Some(id),
            Self::Literal(_)
            | Self::Unique(..)
            | Self::Num(_)
            | Self::Bool
            | Self::Char
            | Self::Str
            | Self::Bytes
            | Self::Decimal
            | Self::BigInt
            | Self::Array(..)
            | Self::Map(..)
            | Self::Set(_)
            | Self::Range(_)
            | Self::ClassObject(_)
            | Self::GeneratorCursor(_)
            | Self::AsyncGeneratorCursor(_)
            | Self::Task(_)
            | Self::TaskHandle(_)
            | Self::Tuple(_)
            | Self::Class(..)
            | Self::Record(_)
            | Self::Fn(_)
            | Self::Nullable(_)
            | Self::Void
            | Self::Never
            | Self::Dynamic(_) => None,
        }
    }
}
