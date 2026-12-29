use super::TypeDesc;
use crate::{ArrayStorage, TypeLiteral};

impl TypeDesc {
    pub fn element_storage(&self) -> Option<ArrayStorage> {
        match self {
            TypeDesc::Num(kind) => Some(ArrayStorage::of_num(*kind)),
            TypeDesc::Union(members) => {
                let mut held = members.iter().map(TypeDesc::element_storage);
                if held.clone().any(|storage| storage.is_none()) {
                    return None;
                }
                Some(if held.all(|storage| storage == Some(ArrayStorage::Ref)) {
                    ArrayStorage::Ref
                } else {
                    ArrayStorage::Boxed
                })
            }
            TypeDesc::Unique { base, .. } => base.element_storage().map(|storage| {
                if storage.widened() == ArrayStorage::Int {
                    ArrayStorage::Int
                } else {
                    storage
                }
            }),
            TypeDesc::Literal(TypeLiteral::Int(_)) => Some(ArrayStorage::Int),
            TypeDesc::Bool | TypeDesc::Literal(TypeLiteral::Bool(_)) => Some(ArrayStorage::Bool),
            TypeDesc::Char | TypeDesc::Literal(TypeLiteral::Char(_)) => Some(ArrayStorage::Char),
            TypeDesc::Str
            | TypeDesc::Literal(TypeLiteral::Str(_))
            | TypeDesc::Any
            | TypeDesc::Null
            | TypeDesc::Nullable(_)
            | TypeDesc::Interface { .. } => Some(ArrayStorage::Boxed),
            TypeDesc::Bytes
            | TypeDesc::Decimal
            | TypeDesc::BigInt
            | TypeDesc::Callable { .. }
            | TypeDesc::Handle { .. }
            | TypeDesc::Array(_)
            | TypeDesc::Map(..)
            | TypeDesc::Set(_)
            | TypeDesc::Tuple(_)
            | TypeDesc::Class { .. }
            | TypeDesc::Object(_) => Some(ArrayStorage::Ref),
            TypeDesc::Enum { plain, .. } => Some(if *plain {
                ArrayStorage::Boxed
            } else {
                ArrayStorage::Ref
            }),
            TypeDesc::Kind(_)
            | TypeDesc::Args { .. }
            | TypeDesc::Enclosing { .. }
            | TypeDesc::Param { .. }
            | TypeDesc::Instance(_) => None,
        }
    }
}
