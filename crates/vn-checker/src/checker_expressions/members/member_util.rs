use super::member_auth::MemberAuth;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::types::{CheckerTyTable, Type};

pub(crate) fn class_type_params(
    resolver: &dyn vn_sem::resolver::ImportResolver,
    name: &str,
    origin: Option<&Arc<str>>,
    bind: &BindResult,
) -> Vec<Arc<str>> {
    let local = params_in(name, bind);
    let declared_here = origin.is_none_or(|o| o.as_ref() == bind.source_file.as_ref())
        && (bind.type_members.classes.contains_key(name)
            || bind.type_members.interfaces.contains_key(name));
    if declared_here || !local.is_empty() {
        return local;
    }
    if let Some(params) = bind
        .core
        .as_ref()
        .and_then(|b| b.class_type_params.get(name))
    {
        return params.clone();
    }
    let origins: Vec<String> = origin.iter().map(|s| s.to_string()).collect();
    resolver
        .find_bind_for_type(name, &origins)
        .map(|b| params_in(name, &b))
        .unwrap_or_default()
}

fn params_in(name: &str, bind: &BindResult) -> Vec<Arc<str>> {
    bind.type_symbol(name)
        .map(|sid| {
            bind.arena
                .get(sid)
                .type_params
                .iter()
                .map(|a| Arc::from(bind.interner.resolve(*a)))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn generic_mapping(
    resolver: &dyn vn_sem::resolver::ImportResolver,
    name: &str,
    args: &[Type],
    origin: Option<&Arc<str>>,
    bind: &BindResult,
) -> FxHashMap<vn_core::Atom, Type> {
    if args.is_empty() {
        return FxHashMap::default();
    }
    class_type_params(resolver, name, origin, bind)
        .into_iter()
        .map(|p| vn_core::Atom::of(&p))
        .zip(args.iter().cloned())
        .collect()
}

fn resolve_extension_symbol_type(bind: &BindResult, mangled: &Arc<str>) -> Option<Type> {
    let scope = bind.scopes.get(bind.global_scope);
    let atom = bind.interner.get(mangled.as_ref())?;
    let sid = scope.resolve(atom, &bind.scopes)?;
    bind.arena.get(sid).ty
}

fn extension_symbol<'b>(
    bind: &'b BindResult,
    mangled: &Arc<str>,
) -> Option<&'b vn_sem::symbol::Symbol> {
    let scope = bind.scopes.get(bind.global_scope);
    let atom = bind.interner.get(mangled.as_ref())?;
    let sid = scope.resolve(atom, &bind.scopes)?;
    Some(bind.arena.get(sid))
}

pub(crate) type Compat<'c> = &'c mut dyn FnMut(&Type, &Type, &mut CheckerTyTable) -> bool;

pub(crate) fn extension_applies(
    bind: &BindResult,
    table: &mut CheckerTyTable,
    mangled: &Arc<str>,
    receiver: &Type,
    compatible: Compat,
) -> bool {
    let Some(sym) = extension_symbol(bind, mangled) else {
        return false;
    };
    if sym.type_param_constraints.iter().all(Option::is_none) {
        return true;
    }
    let Some(declared) = sym.ty.and_then(|ty| match table.get(ty.0) {
        TypeKind::Fn(fid) => table
            .get_function(fid)
            .params
            .first()
            .map(|p| Type::resolved(p.ty)),
        TypeKind::Primitive(_)
        | TypeKind::Unique(..)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Array(_)
        | TypeKind::Union(_)
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Generic(..)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => None,
    }) else {
        return false;
    };
    let names: Vec<Arc<str>> = sym
        .type_params
        .iter()
        .map(|atom| Arc::from(bind.interner.resolve(*atom)))
        .collect();
    let mut mapping: FxHashMap<Arc<str>, Type> = FxHashMap::default();
    crate::checker_type_inferences::collect_type_inferences(
        &declared,
        receiver,
        &names,
        &mut mapping,
        table,
        &bind.interner,
    );
    let by_atom: FxHashMap<vn_core::Atom, Type> = mapping
        .iter()
        .map(|(name, ty)| (vn_core::Atom::of(name), *ty))
        .collect();
    names
        .iter()
        .zip(sym.type_param_constraints.iter())
        .all(|(name, constraint)| {
            let Some(constraint) = constraint else {
                return true;
            };
            let Some(bound) = mapping.get(name).copied() else {
                return false;
            };
            let constraint = constraint.map_generics(&by_atom, table);
            compatible(&constraint, &bound, table)
        })
}

pub(super) fn extension_method_auth(bind: &BindResult, mangled: &Arc<str>) -> MemberAuth {
    let scope = bind.scopes.get(bind.global_scope);
    let sid = bind
        .interner
        .get(mangled.as_ref())
        .and_then(|atom| scope.resolve(atom, &bind.scopes));
    MemberAuth::of(bind, sid)
}

pub(crate) fn extension_site_args(
    checker: &mut crate::checker::Checker,
    bind: &BindResult,
    mangled: &Arc<str>,
    receiver: &Type,
) -> Option<Vec<Type>> {
    extension_symbol(bind, mangled)
        .is_some_and(|sym| sym.takes_type_args)
        .then(|| extension_receiver_args(checker, bind, mangled, receiver))
}

pub(crate) fn extension_receiver_args(
    checker: &mut crate::checker::Checker,
    bind: &BindResult,
    mangled: &Arc<str>,
    receiver: &Type,
) -> Vec<Type> {
    let Some(sym) = extension_symbol(bind, mangled) else {
        return Vec::new();
    };
    let names: Vec<Arc<str>> = sym
        .type_params
        .iter()
        .map(|atom| Arc::from(bind.interner.resolve(*atom)))
        .collect();
    let Some(declared) = sym.ty.and_then(|ty| match checker.ty_table.get(ty.0) {
        TypeKind::Fn(fid) => checker
            .ty_table
            .get_function(fid)
            .params
            .first()
            .map(|p| Type::resolved(p.ty)),
        TypeKind::Primitive(_)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Array(_)
        | TypeKind::Union(_)
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Unique(..)
        | TypeKind::Generic(..)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => None,
    }) else {
        return Vec::new();
    };
    let mut mapping: FxHashMap<Arc<str>, Type> = FxHashMap::default();
    crate::checker_type_inferences::collect_type_inferences(
        &declared,
        receiver,
        &names,
        &mut mapping,
        &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
        &bind.interner,
    );
    names
        .iter()
        .map(|name| {
            mapping
                .get(name)
                .copied()
                .filter(|chosen| !chosen.is_error())
                .unwrap_or(Type::Undetermined)
        })
        .collect()
}

pub(super) fn extension_signature(
    checker: &mut crate::checker::Checker,
    bind: &BindResult,
    mangled: &Arc<str>,
    receiver: &Type,
) -> Option<vn_sem::types::FunctionType> {
    let sym_ty = resolve_extension_symbol_type(bind, mangled)?;
    let TypeKind::Fn(fid) = checker.ty_table.get(sym_ty.0) else {
        return None;
    };
    let ft = checker.ty_table.get_function(fid).clone();
    let (declared_receiver, params) = match ft.params.split_first() {
        Some((first, rest)) if first.name.as_deref() == Some(vn_core::TokenKind::This.as_str()) => {
            (Some(Type::resolved(first.ty)), rest.to_vec())
        }
        Some(_) | None => (None, ft.params.clone()),
    };
    let mut mapping: FxHashMap<Arc<str>, Type> = FxHashMap::default();
    if let Some(declared) = declared_receiver {
        crate::checker_type_inferences::collect_type_inferences(
            &declared,
            receiver,
            &ft.type_params,
            &mut mapping,
            &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
            &bind.interner,
        );
    }
    let params = params
        .into_iter()
        .map(|p| vn_sem::types::FunctionParam {
            ty: crate::generic_substitution::map_generics_cached(
                checker,
                &Type::resolved(p.ty),
                &mapping,
            )
            .0,
            ..p
        })
        .collect();
    let return_type = crate::generic_substitution::map_generics_cached(
        checker,
        &Type::resolved(ft.return_type),
        &mapping,
    )
    .0;
    let open: Vec<usize> = (0..ft.type_params.len())
        .filter(|at| !mapping.contains_key(&ft.type_params[*at]))
        .collect();
    let type_params = open.iter().map(|at| ft.type_params[*at].clone()).collect();
    let type_param_defaults = open
        .iter()
        .map(|at| ft.type_param_defaults.get(*at).copied().flatten())
        .collect();
    let type_param_constraints = open
        .iter()
        .map(|at| ft.type_param_constraints.get(*at).copied().flatten())
        .collect();
    Some(vn_sem::types::FunctionType {
        params,
        return_type,
        is_arrow: ft.is_arrow,
        type_params,
        type_param_defaults,
        type_param_constraints,
    })
}

pub(crate) fn extension_receiver_forms(
    checker: &crate::checker::Checker,
    receiver: &Type,
    member: &str,
    bind: &BindResult,
) -> Vec<String> {
    let mut forms: Vec<String> = vn_core::extension_names::ExtensionKind::ALL
        .into_iter()
        .flat_map(|kind| {
            bind.extensions
                .candidates_named(kind, *receiver, member, &checker.ty_table, &|atom| {
                    Some(checker.resolve_bind_atom(bind, atom))
                })
        })
        .filter_map(|mangled| {
            let sym_ty = resolve_extension_symbol_type(bind, &mangled)?;
            let TypeKind::Fn(fid) = checker.ty_table.get(sym_ty.0) else {
                return None;
            };
            let this = checker.ty_table.get_function(fid).params.first()?.ty;
            let shown = |ty: Type| ty.display(&checker.ty_table, &bind.interner).to_string();
            let receiver = shown(Type::resolved(this));
            let bounds: Vec<String> = extension_symbol(bind, &mangled)?
                .type_params
                .iter()
                .zip(&extension_symbol(bind, &mangled)?.type_param_constraints)
                .filter_map(|(name, bound)| {
                    bound.map(|b| format!("{} extends {}", bind.interner.resolve(*name), shown(b)))
                })
                .collect();
            Some(if bounds.is_empty() {
                receiver
            } else {
                format!("{receiver}' where '{}", bounds.join(", "))
            })
        })
        .collect();
    forms.sort();
    forms.dedup();
    forms
}

pub(super) fn extension_method_type(
    checker: &mut crate::checker::Checker,
    bind: &BindResult,
    mangled: &Arc<str>,
    receiver: &Type,
) -> Option<Type> {
    let signature = extension_signature(checker, bind, mangled, receiver)?;
    Some(Type::fn_(
        signature,
        &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
    ))
}

pub(super) fn extension_getter_type(
    checker: &mut crate::checker::Checker,
    bind: &BindResult,
    mangled: &Arc<str>,
    receiver: &Type,
) -> Option<Type> {
    extension_signature(checker, bind, mangled, receiver).map(|s| Type::resolved(s.return_type))
}

pub(super) fn extension_setter_type(
    checker: &mut crate::checker::Checker,
    bind: &BindResult,
    mangled: &Arc<str>,
    receiver: &Type,
) -> Option<Type> {
    extension_signature(checker, bind, mangled, receiver)
        .and_then(|s| s.params.last().map(|value| Type::resolved(value.ty)))
}

pub(super) fn intrinsic_member_info(
    bind: &BindResult,
    type_name: &str,
    key: &str,
) -> Option<(Type, super::member_auth::MemberAuth)> {
    bind.core
        .as_ref()
        .and_then(|b| b.types.classes.get(type_name))
        .and_then(|members| {
            members
                .members
                .iter()
                .find(|m| m.name.as_ref() == key)
                .map(|m| (m.ty, super::member_auth::MemberAuth::of_info(m)))
        })
}
