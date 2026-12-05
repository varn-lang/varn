use super::compat_lookup::t;
use super::core::types_compatible_impl;
use crate::bind::BindView;
use crate::types::{CheckerTyId, CheckerTyTable, FunctionParam, FunctionType, Type};
use rustc_hash::{FxHashMap, FxHashSet};
use vn_core::TypeKind;

pub(super) fn params_accept(
    target: &[FunctionParam],
    source: &[FunctionParam],
    bind: Option<&BindView>,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    let omissible = |p: &FunctionParam| p.optional || p.is_rest;
    source.iter().skip(target.len()).all(omissible)
        && target.iter().zip(source).all(|(given, taken)| {
            given.is_rest == taken.is_rest
                && (!given.optional || omissible(taken) || t(taken.ty).is_nullable(table))
                && (t(taken.ty).is_unresolved()
                    || types_compatible_impl(
                        &t(taken.ty),
                        &t(given.ty),
                        bind,
                        cache,
                        in_progress,
                        table,
                    ))
        })
}

pub(super) fn fn_signature_compatible_type(
    params: &[FunctionParam],
    return_type: CheckerTyId,
    is_arrow: bool,
    inferred: &Type,
    bind: Option<&BindView>,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    match table.get(inferred.0) {
        TypeKind::Fn(fid2) => {
            let ft2 = table.get_function(fid2).clone();
            let return_ok = matches!(
                table.get(return_type),
                TypeKind::Primitive(vn_core::LangPrimitive::Void)
            ) || types_compatible_impl(
                &t(return_type),
                &t(ft2.return_type),
                bind,
                cache,
                in_progress,
                table,
            );
            return_ok && params_accept(params, &ft2.params, bind, cache, in_progress, table)
        }
        TypeKind::Primitive(_)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Array(_)
        | TypeKind::Union(_)
        | TypeKind::Intersection(_)
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Generic(..)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => {
            let mut owned_table = table.clone();
            let declared = Type::fn_(
                FunctionType {
                    params: params.to_vec(),
                    return_type,
                    is_arrow,
                    type_params: vec![],
                    type_param_defaults: Vec::new(),
                    type_param_constraints: Vec::new(),
                },
                &mut owned_table,
            );
            types_compatible_impl(&declared, inferred, bind, cache, in_progress, &owned_table)
        }
    }
}
pub(super) fn types_compatible_with_fn_signature(
    declared: &Type,
    params: &[FunctionParam],
    return_type: CheckerTyId,
    is_arrow: bool,
    bind: Option<&BindView>,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    match table.get(declared.0) {
        TypeKind::Fn(fid1) => {
            let ft1 = table.get_function(fid1).clone();
            types_compatible_impl(
                &t(ft1.return_type),
                &t(return_type),
                bind,
                cache,
                in_progress,
                table,
            ) && params_accept(&ft1.params, params, bind, cache, in_progress, table)
        }
        TypeKind::Primitive(_)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Array(_)
        | TypeKind::Union(_)
        | TypeKind::Intersection(_)
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Generic(..)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => {
            let mut owned_table = table.clone();
            let inferred = Type::fn_(
                FunctionType {
                    params: params.to_vec(),
                    return_type,
                    is_arrow,
                    type_params: vec![],
                    type_param_defaults: Vec::new(),
                    type_param_constraints: Vec::new(),
                },
                &mut owned_table,
            );
            types_compatible_impl(declared, &inferred, bind, cache, in_progress, &owned_table)
        }
    }
}
