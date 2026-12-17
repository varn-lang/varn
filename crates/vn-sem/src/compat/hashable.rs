use super::members::{names_a_parameter, with_nominal, NominalShape};
use super::resolve::resolve_atom;
use super::sendable::is_sendable;
use crate::bind::BindView;
use crate::symbol::SymbolKind;
use crate::types::{CheckerTyTable, ObjectTypeMember, TyListId, Type, TypeContext};
use rustc_hash::FxHashSet;
use vn_core::{Atom, LangConstraint, LangPrimitive, TypeKind};

pub(super) fn constraint_shortcut(
    declared: &Type,
    inferred: &Type,
    bind: Option<&BindView>,
    table: &CheckerTyTable,
) -> Option<bool> {
    match declared.lang_constraint(table)? {
        LangConstraint::Hashable => Some(is_hashable(inferred, bind, table)),
        LangConstraint::Sendable => Some(is_sendable(inferred, bind, table)),
    }
}

pub fn is_hashable(ty: &Type, bind: Option<&BindView>, table: &CheckerTyTable) -> bool {
    hashable_in(ty, bind, &mut FxHashSet::default(), table)
}

const fn primitive_is_hashable(primitive: LangPrimitive) -> bool {
    match primitive {
        LangPrimitive::Null
        | LangPrimitive::Bool
        | LangPrimitive::Num(_)
        | LangPrimitive::BigInt
        | LangPrimitive::Decimal
        | LangPrimitive::Char
        | LangPrimitive::Str
        | LangPrimitive::Never
        | LangPrimitive::Undetermined
        | LangPrimitive::Error => true,
        LangPrimitive::Void | LangPrimitive::Unknown => false,
    }
}

fn hashable_in(
    ty: &Type,
    bind: Option<&BindView>,
    visiting: &mut FxHashSet<(usize, Type)>,
    table: &CheckerTyTable,
) -> bool {
    let visit = (std::ptr::from_ref(table) as usize, *ty);
    if !visiting.insert(visit) {
        return true;
    }
    let result = hashable_kind(ty, bind, visiting, table);
    visiting.remove(&visit);
    result
}

fn all_hashable(
    list: TyListId,
    bind: Option<&BindView>,
    visiting: &mut FxHashSet<(usize, Type)>,
    table: &CheckerTyTable,
) -> bool {
    table
        .get_list(list)
        .iter()
        .all(|id| hashable_in(&Type::resolved(*id), bind, visiting, table))
}

fn hashable_kind(
    ty: &Type,
    bind: Option<&BindView>,
    visiting: &mut FxHashSet<(usize, Type)>,
    table: &CheckerTyTable,
) -> bool {
    match table.get(ty.0) {
        TypeKind::Primitive(primitive) | TypeKind::Unique(_, _, primitive) => {
            primitive_is_hashable(primitive)
        }
        TypeKind::Literal(literal) => primitive_is_hashable(literal.base()),
        TypeKind::EnumVariant {
            type_args,
            payload_ty,
            ..
        } => {
            all_hashable(type_args, bind, visiting, table)
                && hashable_in(&Type::resolved(payload_ty), bind, visiting, table)
        }
        TypeKind::Tuple(list) | TypeKind::Union(list) => all_hashable(list, bind, visiting, table),
        TypeKind::Record(members) => {
            table
                .get_object_members(members)
                .iter()
                .all(|member| match member {
                    ObjectTypeMember::Property { ty, .. } => {
                        hashable_in(&Type::resolved(*ty), bind, visiting, table)
                    }
                    ObjectTypeMember::Method { .. } | ObjectTypeMember::Callable { .. } => false,
                })
        }
        TypeKind::Array(_)
        | TypeKind::Fn(_)
        | TypeKind::Interface(_)
        | TypeKind::This
        | TypeKind::TypePredicate { .. } => false,
        TypeKind::Named(name, origin) => {
            nominal_is_hashable(name, origin, &[], bind, visiting, table)
        }
        TypeKind::Generic(name, args, origin) => {
            let args: Vec<Type> = table
                .get_list(args)
                .iter()
                .map(|id| Type::resolved(*id))
                .collect();
            nominal_is_hashable(name, origin, &args, bind, visiting, table)
        }
    }
}

fn nominal_is_hashable(
    name: Atom,
    origin: Option<Atom>,
    args: &[Type],
    bind: Option<&BindView>,
    visiting: &mut FxHashSet<(usize, Type)>,
    table: &CheckerTyTable,
) -> bool {
    if vn_core::IdentityType::identify(name, origin).is_some() {
        return true;
    }
    if vn_core::BuiltinType::identify(name, origin).is_some()
        || LangConstraint::identify(name, origin).is_some()
    {
        return false;
    }
    let Some(bind) = bind else {
        return true;
    };
    let Some(name_str) = resolve_atom(Some(bind), name) else {
        return true;
    };
    let origin_str = origin.and_then(|o| resolve_atom(Some(bind), o));
    let origin_str = origin_str.as_deref();

    if origin.is_none() && bind.symbol_kind(&name_str) == Some(SymbolKind::TypeParameter) {
        return bind.type_param_constraint(&name_str).is_some_and(|bound| {
            bound.lang_constraint(table) == Some(LangConstraint::Hashable)
                || hashable_in(&bound, Some(bind), visiting, table)
        });
    }
    with_nominal(&name_str, origin_str, bind, table, |shape| match shape {
        NominalShape::ReferenceClass | NominalShape::Unknown => true,
        NominalShape::Interface => false,
        NominalShape::Aggregate {
            member_types,
            params,
            view,
            table: member_table,
        } => {
            args.iter()
                .all(|arg| hashable_in(arg, Some(bind), visiting, table))
                && member_types.iter().all(|member_ty| {
                    names_a_parameter(member_ty, &params, view, member_table)
                        || hashable_in(member_ty, Some(view), visiting, member_table)
                })
        }
    })
}
