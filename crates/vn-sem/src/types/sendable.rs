use super::{CheckerTyTable, ObjectTypeMember, Type};
use vn_core::{EndpointType, LangPrimitive, TypeKind};

const MAX_DEPTH: u32 = 16;

pub fn is_sendable(ty: &Type, table: &CheckerTyTable) -> bool {
    sendable_at(ty, table, 0)
}

fn sendable_at(ty: &Type, table: &CheckerTyTable, depth: u32) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let inner = |id| sendable_at(&Type::resolved(id), table, depth + 1);
    match table.get(ty.0) {
        TypeKind::Primitive(p) => p.is_value() || p == LangPrimitive::Null,
        TypeKind::Literal(_) | TypeKind::Unique(..) => true,
        TypeKind::Array(element) => inner(element),
        TypeKind::Union(members) => table.get_list(members).iter().all(|member| inner(*member)),
        TypeKind::Record(members) => {
            table
                .get_object_members(members)
                .iter()
                .all(|member| match member {
                    ObjectTypeMember::Property { ty, .. } => inner(*ty),
                    ObjectTypeMember::Method { .. } | ObjectTypeMember::Callable { .. } => false,
                })
        }
        TypeKind::Generic(name, args, origin) => {
            EndpointType::identify(name, origin).is_some()
                && table.get_list(args).iter().all(|arg| inner(*arg))
        }
        TypeKind::This
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Fn(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => false,
    }
}
