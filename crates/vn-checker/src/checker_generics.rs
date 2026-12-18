use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use crate::checker_type_inferences::collect_type_inferences;
use crate::generic_substitution::map_generics_cached;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ast::{Arg, ExprId, ExprKind, Param, TypeNode};
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::symbol::SymbolKind;
use vn_sem::types::{FunctionParam, FunctionType, Type};

pub(crate) fn fn_type_param_names(
    callee: ExprId,
    ft: &FunctionType,
    checker: &mut Checker,
    bind: &BindResult,
) -> Vec<Arc<str>> {
    if !ft.type_params.is_empty() {
        ft.type_params.clone()
    } else if let ExprKind::Identifier { name } = &checker.ast_arena.expr(callee).kind {
        checker.symbol_type_params(bind.interner.resolve(*name), SymbolKind::Function, bind)
    } else {
        Vec::new()
    }
}

pub(crate) fn check_call_type_arg_arity(
    callee: ExprId,
    type_args: &[TypeNode],
    ft: &FunctionType,
    checker: &mut Checker,
    range: &vn_core::source::SourceRange,
    bind: &BindResult,
) {
    if type_args.is_empty() {
        return;
    }
    let expected = fn_type_param_names(callee, ft, checker, bind);
    if expected.len() != type_args.len() {
        checker.emit(
            vn_core::Diagnostic::error(
                vn_core::ErrorCode::WrongTypeArgCount,
                format!(
                    "wrong number of type arguments: expected {} but got {}",
                    expected.len(),
                    type_args.len()
                ),
            )
            .with_range(*range),
        );
    }
}

fn signature_mentions(ft: &FunctionType, name: &str, checker: &Checker, bind: &BindResult) -> bool {
    let mut pending: Vec<Type> = ft
        .params
        .iter()
        .map(|p| Type::resolved(p.ty))
        .chain([Type::resolved(ft.return_type)])
        .collect();
    let mut visited = std::collections::BTreeSet::new();
    while let Some(current) = pending.pop() {
        if !visited.insert(current.0) {
            continue;
        }
        if let TypeKind::Named(atom, _) = checker.ty_table.get(current.0)
            && bind.interner.resolve(atom) == name
        {
            return true;
        }
        pending.extend(current.components(&checker.ty_table));
    }
    false
}

pub(crate) fn build_call_mapping(
    call_index: u32,
    callee: ExprId,
    type_args: &[TypeNode],
    args: &[Arg],
    ft: &FunctionType,
    checker: &mut Checker,
    rec: &mut Recorder,
    bind: &BindResult,
) -> (FxHashMap<Arc<str>, Type>, Vec<Arc<str>>) {
    let fn_type_params = fn_type_param_names(callee, ft, checker, bind);

    if fn_type_params.is_empty() {
        return (FxHashMap::default(), Vec::new());
    }

    if !type_args.is_empty() && type_args.len() == fn_type_params.len() {
        let explicit = fn_type_params
            .iter()
            .zip(
                type_args
                    .iter()
                    .map(|a| checker.resolve_type_node_cached(a, bind)),
            )
            .map(|(k, v)| (k.clone(), v))
            .collect();
        (explicit, Vec::new())
    } else if type_args.is_empty() {
        let mut mapping =
            infer_mapping_from_args(&fn_type_params, &ft.params, args, checker, rec, bind);
        if let Some(expected) = checker
            .cursor
            .expected_type
            .filter(|expected| !expected.is_error())
            .filter(|_| checker.cursor.expected_owner == Some(call_index))
        {
            let mut from_return = FxHashMap::default();
            collect_type_inferences(
                &Type::resolved(ft.return_type),
                &expected,
                &fn_type_params,
                &mut from_return,
                &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
                &bind.interner,
            );
            for (name, ty) in from_return {
                if ty.is_error() {
                    continue;
                }
                mapping.entry(name).or_insert(ty);
            }
        }
        let mut uninferred = Vec::new();
        for tp in &fn_type_params {
            if mapping.contains_key(tp) {
                continue;
            }
            let declared_default = ft
                .type_params
                .iter()
                .position(|n| n == tp)
                .and_then(|i| ft.type_param_defaults.get(i).copied().flatten())
                .map(Type::resolved);
            if declared_default.is_none() && signature_mentions(ft, tp, checker, bind) {
                uninferred.push(tp.clone());
            }
            mapping.insert(tp.clone(), declared_default.unwrap_or(Type::Error));
        }
        (mapping, uninferred)
    } else {
        (
            fn_type_params
                .iter()
                .map(|k| (k.clone(), Type::Error))
                .collect(),
            Vec::new(),
        )
    }
}

fn positional_slot(params: &[FunctionParam], at: usize, checker: &Checker) -> Option<Type> {
    match params.iter().position(|p| p.is_rest) {
        Some(rest) if at >= rest => rest_element(Type::resolved(params[rest].ty), checker),
        Some(_) | None => params.get(at).map(|p| Type::resolved(p.ty)),
    }
}

fn rest_element(rest: Type, checker: &Checker) -> Option<Type> {
    if let TypeKind::Array(element) = checker.ty_table.get(rest.0) {
        Some(Type::resolved(element))
    } else {
        None
    }
}

pub(crate) fn infer_mapping_from_args(
    type_params: &[Arc<str>],
    param_types: &[FunctionParam],
    args: &[Arg],
    checker: &mut Checker,
    rec: &mut Recorder,
    bind: &BindResult,
) -> FxHashMap<Arc<str>, Type> {
    let mut mapping = FxHashMap::default();

    let mut taken = vec![false; param_types.len()];
    for arg in args.iter() {
        if let Arg::Named { label, .. } = arg
            && let Some(idx) = param_types
                .iter()
                .position(|p| p.name.as_deref() == Some(label.as_str()))
        {
            taken[idx] = true;
        }
    }
    let mut aligned: Vec<(Type, &Arg)> = Vec::new();
    let mut spread: Vec<(Type, Type)> = Vec::new();
    let mut positional_idx = 0usize;
    for arg in args.iter() {
        match arg {
            Arg::Named { label, .. } => {
                if let Some(param) = param_types
                    .iter()
                    .find(|p| p.name.as_deref() == Some(label.as_str()))
                {
                    aligned.push((Type::resolved(param.ty), arg));
                }
            }
            Arg::Positional(_) => {
                while positional_idx < param_types.len() && taken[positional_idx] {
                    positional_idx += 1;
                }
                if let Some(slot) = positional_slot(param_types, positional_idx, checker) {
                    aligned.push((slot, arg));
                }
                positional_idx += 1;
            }
            Arg::Spread(e) => {
                if matches!(
                    &checker.ast_arena.expr(*e).kind,
                    ExprKind::Array { elements } if elements.is_empty()
                ) {
                    continue;
                }
                let spread_ty = checker.infer_type(rec, *e, bind);
                if let TypeKind::Tuple(list) = checker.ty_table.get(spread_ty.0) {
                    for element in checker.ty_table.get_list(list).to_vec() {
                        if let Some(slot) = positional_slot(param_types, positional_idx, checker) {
                            spread.push((slot, Type::resolved(element)));
                        }
                        positional_idx += 1;
                    }
                } else if let Some(rest) = param_types.iter().find(|p| p.is_rest) {
                    spread.push((Type::resolved(rest.ty), spread_ty));
                }
            }
        }
    }

    for (param, element) in spread {
        collect_type_inferences(
            &param,
            &element,
            type_params,
            &mut mapping,
            &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
            &bind.interner,
        );
    }

    let mut deferred: Vec<(Type, Type)> = Vec::new();
    let mut deferred_exprs: Vec<vn_core::ast::AstId> = Vec::new();
    for (param, arg) in aligned.iter().copied() {
        if takes_context(arg, checker) {
            continue;
        }
        let arg_ty = match arg {
            Arg::Positional(e) => checker.infer_type(rec, *e, bind),
            Arg::Named { value, .. } => checker.infer_type(rec, *value, bind),
            Arg::Spread(_) => continue,
        };
        if checker.generic_signature(arg_ty).is_some() {
            deferred.push((param, arg_ty));
            deferred_exprs.push(match arg {
                Arg::Positional(e) => e.index(),
                Arg::Named { value, .. } => value.index(),
                Arg::Spread(e) => e.index(),
            });
            continue;
        }
        let arg_ty = checker.declared_instance(param, arg_ty, bind);
        collect_type_inferences(
            &param,
            &arg_ty,
            type_params,
            &mut mapping,
            &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
            &bind.interner,
        );
    }

    for (param, arg) in aligned.iter().copied() {
        if !takes_context(arg, checker) {
            continue;
        }

        let mapped_param_ty = map_generics_cached(checker, &param, &mapping);
        let arg_ty = match arg {
            Arg::Positional(e) | Arg::Named { value: e, .. }
                if matches!(checker.ast_arena.expr(*e).kind, ExprKind::Array { .. }) =>
            {
                checker.infer_expecting(rec, *e, mapped_param_ty, bind)
            }
            Arg::Positional(e) | Arg::Named { value: e, .. } => {
                let mapped_kind = checker.ty_table.get(mapped_param_ty.0);
                if let TypeKind::Fn(fid) = mapped_kind {
                    let expected_fn = checker.ty_table.get_function(fid).clone();
                    if let Some(concrete) =
                        infer_arrow_with_context(*e, &expected_fn, checker, rec, bind)
                    {
                        collect_type_inferences(
                            &param,
                            &concrete,
                            type_params,
                            &mut mapping,
                            &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
                            &bind.interner,
                        );
                        continue;
                    }
                }
                checker.infer_type(rec, *e, bind)
            }
            Arg::Spread(_) => continue,
        };
        collect_type_inferences(
            &param,
            &arg_ty,
            type_params,
            &mut mapping,
            &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
            &bind.interner,
        );
    }

    checker.infer_from_generic_values(&deferred, type_params, &mut mapping, bind);
    for ((param, generic), expr) in deferred.iter().zip(deferred_exprs) {
        let expected = map_generics_cached(checker, param, &mapping);
        if let Some((instance, chosen)) =
            checker.instantiate_function_chosen(*generic, expected, &[], bind)
        {
            rec.desugar.value_instances.insert(
                expr,
                vn_sem::output::ValueInstance {
                    ty: instance,
                    args: chosen,
                },
            );
        }
    }

    mapping
}

fn takes_context(arg: &Arg, checker: &Checker) -> bool {
    let value = match arg {
        Arg::Positional(e) | Arg::Named { value: e, .. } => *e,
        Arg::Spread(_) => return false,
    };
    matches!(
        checker.ast_arena.expr(value).kind,
        ExprKind::Arrow { .. } | ExprKind::Array { .. }
    )
}

fn infer_arrow_with_context(
    expr: ExprId,
    expected_fn: &FunctionType,
    checker: &mut Checker,
    rec: &mut Recorder,
    bind: &BindResult,
) -> Option<Type> {
    let ExprKind::Arrow {
        type_params: _,
        params,
        return_type,
        body,
        is_async,
    } = checker.ast_arena.expr(expr).kind.clone()
    else {
        return None;
    };
    let expected = Type::fn_(
        expected_fn.clone(),
        &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
    );
    Some(checker.with_expected(Some(expected), |c| {
        c.infer_arrow_type(rec, expr, &params, &return_type, *body, is_async, bind)
    }))
}

pub(crate) fn find_arrow_scope(
    current_scope: vn_sem::scope::ScopeId,
    params: &[Param],
    bind: &BindResult,
) -> Option<vn_sem::scope::ScopeId> {
    if params.is_empty() {
        return None;
    }
    let param_names: Vec<&str> = params
        .iter()
        .flat_map(|p| p.pattern.bound_names())
        .map(|atom| bind.interner.resolve(atom))
        .filter(|name| *name != vn_core::TokenKind::Placeholder.as_str())
        .collect();

    if param_names.is_empty() {
        return None;
    }

    let children = &bind.scopes.get(current_scope).children;
    for &child_id in children {
        let child_scope = bind.scopes.get(child_id);
        let mut matches = true;
        for name in &param_names {
            let found = bind
                .interner
                .get(name)
                .is_some_and(|atom| child_scope.bindings.contains_key(&atom));
            if !found {
                matches = false;
                break;
            }
        }
        if matches {
            return Some(child_id);
        }
    }
    None
}
