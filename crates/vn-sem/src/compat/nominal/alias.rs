use super::super::compat_lookup::named_members;
use super::super::core::types_compatible_impl;
use super::super::resolve::resolve_atom;
use crate::bind::BindView;
use crate::types::{CheckerTyTable, Type};
use rustc_hash::{FxHashMap, FxHashSet};
use vn_core::TypeKind;

fn is_alias_only(bind: &BindView, name: vn_core::Atom, origin: Option<vn_core::Atom>) -> bool {
    let Some(name_s) = resolve_atom(Some(bind), name) else {
        return false;
    };
    let origin_s = origin.and_then(|o| resolve_atom(Some(bind), o));
    named_members(bind, &name_s, origin_s.as_deref()).is_none()
        && named_alias(bind, &name_s, origin_s.as_deref()).is_some()
}

pub(super) fn alias_side(
    declared: &Type,
    inferred: &Type,
    dn: vn_core::Atom,
    origin_d: Option<vn_core::Atom>,
    in_: vn_core::Atom,
    origin_i: Option<vn_core::Atom>,
    bind: Option<&BindView>,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> Option<bool> {
    let bind = bind?;
    if is_alias_only(bind, dn, origin_d) {
        return Some(named_fallback(
            declared,
            inferred,
            dn,
            origin_d,
            Some(bind),
            cache,
            in_progress,
            table,
            true,
        ));
    }
    if is_alias_only(bind, in_, origin_i) {
        return Some(named_fallback(
            declared,
            inferred,
            in_,
            origin_i,
            Some(bind),
            cache,
            in_progress,
            table,
            false,
        ));
    }
    None
}

pub(super) fn named_alias(bind: &BindView, name: &str, origin: Option<&str>) -> Option<Type> {
    use crate::types::TypeContext;
    bind.resolve_type_alias(name, origin)
}

pub fn expanded_alias(ty: &Type, bind: Option<&BindView>, table: &CheckerTyTable) -> Option<Type> {
    use crate::types::TypeContext;
    let TypeKind::Named(name, origin) = table.get(ty.0) else {
        return None;
    };
    let bind = bind?;
    let name = resolve_atom(Some(bind), name)?;
    let origin = origin.and_then(|o| resolve_atom(Some(bind), o));
    bind.resolve_type_alias(&name, origin.as_deref())
        .filter(|expanded| expanded.0 != ty.0)
}

pub(super) fn named_fallback(
    declared: &Type,
    inferred: &Type,
    name: vn_core::Atom,
    origin: Option<vn_core::Atom>,
    bind: Option<&BindView>,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
    is_declared: bool,
) -> bool {
    use crate::types::TypeContext;
    let Some(bind) = bind else { return false };
    let Some(name_s) = resolve_atom(Some(bind), name) else {
        return false;
    };
    let origin_s = origin.and_then(|o| resolve_atom(Some(bind), o));
    let Some(expanded) = bind.resolve_type_alias(&name_s, origin_s.as_deref()) else {
        return false;
    };
    if is_declared {
        if expanded.0 != declared.0 {
            return types_compatible_impl(
                &expanded,
                inferred,
                Some(bind),
                cache,
                in_progress,
                table,
            );
        }
    } else if expanded.0 != inferred.0 {
        return types_compatible_impl(declared, &expanded, Some(bind), cache, in_progress, table);
    }
    false
}
