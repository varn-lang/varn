use super::{CheckerTyTable, ObjectTypeMember, Type};
use vn_core::{Atom, EndpointType, LangPrimitive, TypeKind};

const MAX_DEPTH: u32 = 16;

pub type NamedSendable<'a> = &'a mut dyn FnMut(Atom, Option<Atom>, u32) -> bool;

pub fn is_sendable(ty: &Type, table: &CheckerTyTable, named: NamedSendable<'_>) -> bool {
    is_sendable_at(ty, table, 0, named)
}

pub fn is_sendable_at(
    ty: &Type,
    table: &CheckerTyTable,
    depth: u32,
    named: NamedSendable<'_>,
) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    match table.get(ty.0) {
        TypeKind::Primitive(p) => p.is_value() || p == LangPrimitive::Null,
        TypeKind::Literal(_) | TypeKind::Unique(..) => true,
        TypeKind::Array(element) => {
            is_sendable_at(&Type::resolved(element), table, depth + 1, named)
        }
        TypeKind::Union(members) => table
            .get_list(members)
            .iter()
            .all(|member| is_sendable_at(&Type::resolved(*member), table, depth + 1, &mut *named)),
        TypeKind::Record(members) => {
            table
                .get_object_members(members)
                .iter()
                .all(|member| match member {
                    ObjectTypeMember::Property { ty, .. } => {
                        is_sendable_at(&Type::resolved(*ty), table, depth + 1, &mut *named)
                    }
                    ObjectTypeMember::Method { .. } | ObjectTypeMember::Callable { .. } => false,
                })
        }
        TypeKind::Named(name, origin) => named(name, origin, depth + 1),
        TypeKind::Generic(name, args, origin) => {
            EndpointType::identify(name, origin).is_some()
                && table
                    .get_list(args)
                    .iter()
                    .all(|arg| is_sendable_at(&Type::resolved(*arg), table, depth + 1, &mut *named))
        }
        TypeKind::This
        | TypeKind::Tuple(_)
        | TypeKind::Fn(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => false,
    }
}
