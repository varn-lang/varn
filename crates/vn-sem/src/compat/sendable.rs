use super::members::{names_a_parameter, with_nominal, NominalShape};
use super::resolve::resolve_atom;
use crate::bind::BindView;
use crate::symbol::SymbolKind;
use crate::types::{CheckerTyTable, ObjectTypeMember, TyListId, Type, TypeContext};
use rustc_hash::FxHashSet;
use vn_core::{Atom, BuiltinType, EndpointType, LangConstraint, LangPrimitive, TypeKind};

pub fn is_sendable(ty: &Type, bind: Option<&BindView>, table: &CheckerTyTable) -> bool {
    sendable_in(ty, bind, &mut FxHashSet::default(), table)
}

fn sendable_in(
    ty: &Type,
    bind: Option<&BindView>,
    visiting: &mut FxHashSet<(usize, Type)>,
    table: &CheckerTyTable,
) -> bool {
    let visit = (std::ptr::from_ref(table) as usize, *ty);
    if !visiting.insert(visit) {
        return true;
    }
    let result = sendable_kind(ty, bind, visiting, table);
    visiting.remove(&visit);
    result
}

fn all_sendable(
    list: TyListId,
    bind: Option<&BindView>,
    visiting: &mut FxHashSet<(usize, Type)>,
    table: &CheckerTyTable,
) -> bool {
    table
        .get_list(list)
        .iter()
        .all(|id| sendable_in(&Type::resolved(*id), bind, visiting, table))
}

const fn primitive_is_sendable(primitive: LangPrimitive) -> bool {
    match primitive {
        LangPrimitive::Null
        | LangPrimitive::Bool
        | LangPrimitive::Num(_)
        | LangPrimitive::BigInt
        | LangPrimitive::Decimal
        | LangPrimitive::Char
        | LangPrimitive::Str => true,
        LangPrimitive::Void
        | LangPrimitive::Never
        | LangPrimitive::Unknown
        | LangPrimitive::Undetermined
        | LangPrimitive::Error => false,
    }
}

fn sendable_kind(
    ty: &Type,
    bind: Option<&BindView>,
    visiting: &mut FxHashSet<(usize, Type)>,
    table: &CheckerTyTable,
) -> bool {
    match table.get(ty.0) {
        TypeKind::Primitive(primitive) | TypeKind::Unique(_, _, primitive) => {
            primitive_is_sendable(primitive)
        }
        TypeKind::Literal(literal) => primitive_is_sendable(literal.base()),
        TypeKind::Array(element) => sendable_in(&Type::resolved(element), bind, visiting, table),
        TypeKind::Union(list) => all_sendable(list, bind, visiting, table),
        TypeKind::Record(members) => {
            table
                .get_object_members(members)
                .iter()
                .all(|member| match member {
                    ObjectTypeMember::Property { ty, .. } => {
                        sendable_in(&Type::resolved(*ty), bind, visiting, table)
                    }
                    ObjectTypeMember::Method { .. } | ObjectTypeMember::Callable { .. } => false,
                })
        }
        TypeKind::Named(name, origin) => {
            nominal_is_sendable(name, origin, &[], bind, visiting, table)
        }
        TypeKind::Generic(name, args, origin) => {
            let args: Vec<Type> = table
                .get_list(args)
                .iter()
                .map(|id| Type::resolved(*id))
                .collect();
            nominal_is_sendable(name, origin, &args, bind, visiting, table)
        }
        TypeKind::Tuple(_)
        | TypeKind::Fn(_)
        | TypeKind::Interface(_)
        | TypeKind::This
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => false,
    }
}

fn nominal_is_sendable(
    name: Atom,
    origin: Option<Atom>,
    args: &[Type],
    bind: Option<&BindView>,
    visiting: &mut FxHashSet<(usize, Type)>,
    table: &CheckerTyTable,
) -> bool {
    if EndpointType::identify(name, origin).is_some() {
        return args
            .iter()
            .all(|arg| sendable_in(arg, bind, visiting, table));
    }
    if let Some(builtin) = BuiltinType::identify(name, origin) {
        return match builtin {
            BuiltinType::Array
            | BuiltinType::ReadonlyArray
            | BuiltinType::Map
            | BuiltinType::ReadonlyMap
            | BuiltinType::Set
            | BuiltinType::ReadonlySet => args
                .iter()
                .all(|arg| sendable_in(arg, bind, visiting, table)),
            BuiltinType::Range
            | BuiltinType::Bytes
            | BuiltinType::Task
            | BuiltinType::TaskHandle
            | BuiltinType::GeneratorCursor
            | BuiltinType::AsyncGeneratorCursor
            | BuiltinType::Class => false,
        };
    }
    if vn_core::IdentityType::identify(name, origin).is_some()
        || LangConstraint::identify(name, origin).is_some()
    {
        return false;
    }
    let Some(bind) = bind else {
        return false;
    };
    let Some(name_str) = resolve_atom(Some(bind), name) else {
        return false;
    };
    let origin_str = origin.and_then(|o| resolve_atom(Some(bind), o));
    let origin_str = origin_str.as_deref();

    if origin.is_none() && bind.symbol_kind(&name_str) == Some(SymbolKind::TypeParameter) {
        return bind.type_param_constraint(&name_str).is_some_and(|bound| {
            bound.lang_constraint(table) == Some(LangConstraint::Sendable)
                || sendable_in(&bound, Some(bind), visiting, table)
        });
    }
    with_nominal(&name_str, origin_str, bind, table, |shape| match shape {
        NominalShape::ReferenceClass | NominalShape::Interface | NominalShape::Unknown => false,
        NominalShape::Aggregate {
            member_types,
            params,
            view,
            table: member_table,
        } => {
            args.iter()
                .all(|arg| sendable_in(arg, Some(bind), visiting, table))
                && member_types.iter().all(|member_ty| {
                    names_a_parameter(member_ty, &params, view, member_table)
                        || sendable_in(member_ty, Some(view), visiting, member_table)
                })
        }
    })
}
