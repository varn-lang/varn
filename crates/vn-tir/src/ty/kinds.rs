use super::table::TyTable;
use super::{BackendTy, DynReason};
use vn_core::TypeLiteral;

impl BackendTy {
    pub const INT: Self = Self::Num(vn_core::NumKind::INT);
    pub const FLOAT: Self = Self::Num(vn_core::NumKind::FLOAT);

    pub const fn class(id: super::ClassId) -> Self {
        Self::Class(id, super::TyListId::NONE)
    }

    pub const fn enumeration(id: super::EnumId) -> Self {
        Self::Enum(id, super::TyListId::NONE)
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
            | Self::Array(_)
            | Self::Map(..)
            | Self::Set(_)
            | Self::Range(_)
            | Self::ClassObject(_)
            | Self::Generator(_)
            | Self::AsyncGenerator(_)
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
            | Self::Array(_)
            | Self::Map(..)
            | Self::Set(_)
            | Self::Range(_)
            | Self::ClassObject(_)
            | Self::Generator(_)
            | Self::AsyncGenerator(_)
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

    pub fn remembers_its_type(self) -> bool {
        match self {
            BackendTy::Unique(..) => true,
            BackendTy::Num(kind) => !kind.is_default_width(),
            BackendTy::Literal(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::ClassObject(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::Task(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => false,
        }
    }

    pub fn representation(self) -> Self {
        match self {
            BackendTy::Unique(_, base) => base.representation(),
            BackendTy::Literal(TypeLiteral::Int(_)) => BackendTy::INT,
            BackendTy::Literal(TypeLiteral::Str(_)) => BackendTy::Str,
            BackendTy::Literal(TypeLiteral::Bool(_)) => BackendTy::Bool,
            BackendTy::Literal(TypeLiteral::Char(_)) => BackendTy::Char,
            other @ BackendTy::Num(_)
            | other @ BackendTy::Bool
            | other @ BackendTy::Char
            | other @ BackendTy::Str
            | other @ BackendTy::Bytes
            | other @ BackendTy::Decimal
            | other @ BackendTy::BigInt
            | other @ BackendTy::Array(_)
            | other @ BackendTy::Map(..)
            | other @ BackendTy::Set(_)
            | other @ BackendTy::Range(_)
            | other @ BackendTy::Task(_)
            | other @ BackendTy::Generator(_)
            | other @ BackendTy::AsyncGenerator(_)
            | other @ BackendTy::ClassObject(_)
            | other @ BackendTy::TaskHandle(_)
            | other @ BackendTy::Tuple(_)
            | other @ BackendTy::Record(_)
            | other @ BackendTy::Class(..)
            | other @ BackendTy::Enum(..)
            | other @ BackendTy::Fn(_)
            | other @ BackendTy::Nullable(_)
            | other @ BackendTy::Void
            | other @ BackendTy::Never
            | other @ BackendTy::Dynamic(_) => other,
        }
    }

    pub fn is_boxed(self) -> bool {
        matches!(
            self,
            BackendTy::Decimal
                | BackendTy::BigInt
                | BackendTy::Void
                | BackendTy::Never
                | BackendTy::Dynamic(_)
        )
    }

    pub fn field_kind(self, types: &TyTable) -> Option<vn_core::FieldKind> {
        if let BackendTy::Nullable(_) = self {
            return self
                .non_nullable(types)
                .exact_field_kind(types)
                .map(vn_core::FieldKind::nullable);
        }
        self.exact_field_kind(types).map(vn_core::FieldKind::exact)
    }

    fn exact_field_kind(self, types: &TyTable) -> Option<vn_core::RuntimeKind> {
        use vn_core::RuntimeKind as T;
        match self {
            BackendTy::Unique(..) | BackendTy::Literal(_) => {
                self.representation().exact_field_kind(types)
            }
            BackendTy::Num(k) => Some(T::storage_of_num(k)),
            BackendTy::Bool => Some(T::Bool),
            BackendTy::Str => Some(T::Str),
            BackendTy::Bytes => Some(T::Bytes),
            BackendTy::Char => Some(T::Char),
            BackendTy::Decimal => Some(T::Decimal),
            BackendTy::BigInt => Some(T::BigInt),
            BackendTy::Array(_) => Some(T::Array),
            BackendTy::Set(_) => Some(T::Set),
            BackendTy::Map(..) => Some(T::Map),
            BackendTy::Class(..) => Some(T::Class),
            BackendTy::Record(_) => Some(T::Object),
            BackendTy::Tuple(_) => Some(T::Tuple),
            BackendTy::Enum(id, _) if types.is_plain_enum(id) => Some(T::Variant),
            BackendTy::Enum(..) => Some(T::Enum),
            BackendTy::Fn(_) => Some(T::Function),
            BackendTy::Range(_) => Some(T::Range),
            BackendTy::Task(_) => Some(T::Task),
            BackendTy::Generator(_) => Some(T::Generator),
            BackendTy::AsyncGenerator(_) => Some(T::AsyncGenerator),
            BackendTy::TaskHandle(_) => Some(T::TaskHandle),
            BackendTy::Dynamic(
                DynReason::HostBoundary
                | DynReason::Union(_)
                | DynReason::IndexSignature
                | DynReason::Declared
                | DynReason::Opaque
                | DynReason::CoreMember
                | DynReason::Spread
                | DynReason::Interface(_)
                | DynReason::Generic
                | DynReason::Param(_)
                | DynReason::Boxed
                | DynReason::Runtime,
            )
            | BackendTy::ClassObject(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never => None,
        }
    }

    pub fn non_nullable(self, t: &TyTable) -> BackendTy {
        self.non_nullable_with_depth(t, 0)
    }

    fn non_nullable_with_depth(self, t: &TyTable, depth: usize) -> BackendTy {
        const DEPTH_LIMIT: usize = 32;
        match self {
            BackendTy::Nullable(inner) if depth < DEPTH_LIMIT && t.contains(inner) => {
                t.get(inner).non_nullable_with_depth(t, depth + 1)
            }
            other @ BackendTy::Unique(..)
            | other @ BackendTy::Literal(_)
            | other @ BackendTy::Num(_)
            | other @ BackendTy::Bool
            | other @ BackendTy::Char
            | other @ BackendTy::Str
            | other @ BackendTy::Bytes
            | other @ BackendTy::Decimal
            | other @ BackendTy::BigInt
            | other @ BackendTy::Array(_)
            | other @ BackendTy::Map(..)
            | other @ BackendTy::Set(_)
            | other @ BackendTy::Range(_)
            | other @ BackendTy::Task(_)
            | other @ BackendTy::Generator(_)
            | other @ BackendTy::AsyncGenerator(_)
            | other @ BackendTy::ClassObject(_)
            | other @ BackendTy::TaskHandle(_)
            | other @ BackendTy::Tuple(_)
            | other @ BackendTy::Record(_)
            | other @ BackendTy::Class(..)
            | other @ BackendTy::Enum(..)
            | other @ BackendTy::Fn(_)
            | other @ BackendTy::Nullable(_)
            | other @ BackendTy::Void
            | other @ BackendTy::Never
            | other @ BackendTy::Dynamic(_) => other,
        }
    }
}
