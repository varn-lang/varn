use crate::types::{CheckerTyTable, Type, TypeContext};
use vn_core::ast::TypeNode;
use vn_core::TypeKind;

const MAX_ALIAS_EXPANSION: usize = 64;

use super::aliases::try_stdlib_generic_alias;
use super::contexts::AliasSubstitutionContext;
use super::names::written_name;
use super::resolve_type_node;

pub(super) fn resolve_generic_type(
    path: &vn_core::ast::QualifiedName,
    args: &[TypeNode],
    ctx: Option<&dyn TypeContext>,
    interner: &vn_core::AtomInterner,
    table: &mut CheckerTyTable,
) -> Type {
    let written = written_name(path, ctx, interner, table);
    let name = written.atom;
    let name_str = written.text.clone();
    if name_str.as_ref() == vn_core::well_known::RECORD
        && ctx.and_then(|c| c.symbol_kind(&name_str)).is_none()
    {
        return Type::Dynamic;
    }
    let resolved_args: Vec<Type> = args
        .iter()
        .map(|m| resolve_type_node(m, ctx, table))
        .collect();

    if let Some(member) = super::qualified::qualified_type(&written.segments, ctx, table) {
        if let TypeKind::Named(declared, origin) = table.get(member.0) {
            return Type::generic_atom(declared, resolved_args, origin, table);
        }
        return member;
    }

    if let Some((params, alias_node)) = ctx.and_then(|c| c.get_alias_node(&name_str))
        && !params.is_empty()
    {
        let args = complete_arguments(&name_str, &resolved_args, ctx, table);
        if args.len() != params.len() {
            return Type::Error;
        }
        if ctx.map_or(0, |c| c.alias_expansion_depth()) >= MAX_ALIAS_EXPANSION {
            return Type::Error;
        }
        let alias_ctx = AliasSubstitutionContext {
            inner: ctx,
            params,
            args,
        };
        return resolve_type_node(&alias_node, Some(&alias_ctx), table);
    }

    if let Some(ty) = try_stdlib_generic_alias(&name_str, &resolved_args, ctx, table) {
        return ty;
    }

    let origin = nominal_origin(&name_str, ctx, table);
    let args = complete_arguments(&name_str, &resolved_args, ctx, table);
    Type::generic_atom(name, args, origin, table)
}

pub fn complete_arguments(
    name: &str,
    given: &[Type],
    ctx: Option<&dyn TypeContext>,
    table: &mut CheckerTyTable,
) -> Vec<Type> {
    let Some(defaults) = ctx.and_then(|c| c.generic_defaults(name)) else {
        return given.to_vec();
    };
    let mut mapping: rustc_hash::FxHashMap<vn_core::Atom, Type> = defaults
        .iter()
        .map(|(param, _)| *param)
        .zip(given.iter().copied())
        .collect();
    let mut args = given.to_vec();
    for (param, default) in defaults.into_iter().skip(given.len()) {
        let Some(default) = default else {
            return given.to_vec();
        };
        let filled = default.map_generics(&mapping, table);
        mapping.insert(param, filled);
        args.push(filled);
    }
    args
}

pub fn nominal_origin(
    name_str: &str,
    ctx: Option<&dyn TypeContext>,
    table: &mut CheckerTyTable,
) -> Option<vn_core::Atom> {
    let source_origin = ctx
        .and_then(|c| c.source_file())
        .map(|s| table.intern_name(s));
    if ctx
        .and_then(|c| c.symbol_kind(name_str))
        .is_some_and(|k| !k.denotes_type())
        && let Some(core) = core_type_origin(name_str, ctx)
    {
        return Some(core);
    }
    ctx.and_then(|c| c.resolve_symbol(name_str))
        .and_then(|t| match table.get(t.0) {
            TypeKind::Named(_, o) | TypeKind::Generic(_, _, o) => o,
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => None,
        })
        .or_else(|| ctx.and_then(|c| c.symbol_origin(name_str)))
        .or(source_origin)
}

fn core_type_origin(name_str: &str, ctx: Option<&dyn TypeContext>) -> Option<vn_core::Atom> {
    let core = ctx?.resolver()?.core_exports();
    let sym = core.symbols.get(name_str)?;
    sym.kind
        .denotes_type()
        .then_some(sym.origin_module)
        .flatten()
}

pub(super) fn resolve_named_type(
    path: &vn_core::ast::QualifiedName,
    ctx: Option<&dyn TypeContext>,
    interner: &vn_core::AtomInterner,
    table: &mut CheckerTyTable,
) -> Type {
    use super::aliases::resolve_primitive;
    let written = written_name(path, ctx, interner, table);
    let name_str = written.text.clone();
    if let Some(member) = super::qualified::qualified_type(&written.segments, ctx, table) {
        return member;
    }
    let prim = resolve_primitive(&name_str, ctx, table);
    if !matches!(table.get(prim.0), TypeKind::Named(_, _)) {
        return prim;
    }

    if let Some((params, alias_node)) = ctx.and_then(|c| c.get_alias_node(&name_str)) {
        if params.is_empty() {
            return resolve_type_node(&alias_node, ctx, table);
        }
        let args = complete_arguments(&name_str, &[], ctx, table);
        if args.len() == params.len() {
            if ctx.map_or(0, |c| c.alias_expansion_depth()) >= MAX_ALIAS_EXPANSION {
                return Type::Error;
            }
            let alias_ctx = AliasSubstitutionContext {
                inner: ctx,
                params,
                args,
            };
            return resolve_type_node(&alias_node, Some(&alias_ctx), table);
        }
    }

    if let Some(resolved) = ctx.and_then(|c| c.resolve_symbol(&name_str)) {
        if let (TypeKind::Named(_, None), Some(origin)) = (
            table.get(resolved.0),
            ctx.and_then(|c| c.symbol_origin(&name_str)),
        ) {
            return resolved.with_origin(origin, table);
        }
        if let TypeKind::Named(n, o) = table.get(resolved.0) {
            let args = complete_arguments(&name_str, &[], ctx, table);
            if !args.is_empty() {
                return Type::generic_atom(n, args, o, table);
            }
        }
        return resolved;
    }

    prim
}
