use super::{CheckerTyTable, Type};
use vn_core::{EndpointType, LangPrimitive, TypeKind};

pub fn is_sendable(ty: &Type, table: &CheckerTyTable) -> bool {
    match table.get(ty.0) {
        TypeKind::Primitive(p) => p.is_value() || p == LangPrimitive::Null,
        TypeKind::Literal(_) | TypeKind::Unique(..) => true,
        TypeKind::Array(inner) => is_sendable(&Type::resolved(inner), table),
        TypeKind::Union(members) => table
            .get_list(members)
            .iter()
            .all(|member| is_sendable(&Type::resolved(*member), table)),
        TypeKind::Generic(name, args, origin) => {
            EndpointType::identify(name, origin).is_some()
                && table
                    .get_list(args)
                    .iter()
                    .all(|arg| is_sendable(&Type::resolved(*arg), table))
        }
        TypeKind::This
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Fn(_)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => false,
    }
}
