use crate::types::{CheckerTyTable, Type, TypeContext};
use vn_core::ast::TypeNode;
use vn_core::TypeKind;

use super::aliases::try_stdlib_generic_alias;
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
        return Type::Unknown;
    }
    let resolved_args: Vec<Type> = args
        .iter()
        .map(|m| resolve_type_node(m, ctx, table))
        .collect();

    if let Some(alias) = super::declared_alias(&written.segments, ctx, table) {
        return alias.expand(&resolved_args, ctx, table);
    }
    if let Some(member) = super::qualified_type(&written.segments, ctx, table) {
        if let TypeKind::Named(declared, origin) = table.get(member.0) {
            let args = complete_qualified(&written.segments, &resolved_args, ctx, table);
            return Type::generic_atom(declared, args, origin, table);
        }
        return member;
    }

    if let Some(ty) = try_stdlib_generic_alias(&name_str, &resolved_args, ctx, table) {
        return ty;
    }

    let origin = nominal_origin(&name_str, ctx, table);
    let name = match ctx
        .and_then(|c| c.resolve_symbol(&name_str))
        .map(|declared| table.get(declared.0))
    {
        Some(TypeKind::Named(declared, home)) if home == origin => declared,
        Some(_) | None => name,
    };
    let args = complete_arguments(&name_str, &resolved_args, ctx, table);
    Type::generic_atom(name, args, origin, table)
}

pub fn complete_arguments(
    name: &str,
    given: &[Type],
    ctx: Option<&dyn TypeContext>,
    table: &mut CheckerTyTable,
) -> Vec<Type> {
    let Some(defaults) = ctx.and_then(|c| super::declared::accepted_by(name, c)) else {
        return given.to_vec();
    };
    super::declared::complete_with(&defaults, given, table)
}

fn complete_qualified(
    segments: &[std::sync::Arc<str>],
    given: &[Type],
    ctx: Option<&dyn TypeContext>,
    table: &mut CheckerTyTable,
) -> Vec<Type> {
    let accepted = super::declared_type_params(segments, ctx, table).unwrap_or_default();
    super::declared::complete_with(&accepted, given, table)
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
        && let Some(core) = ctx.and_then(|c| core_type(name_str, c))
    {
        return core.origin_module;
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

pub(super) fn core_type(name: &str, ctx: &dyn TypeContext) -> Option<crate::symbol::Symbol> {
    let core = ctx.resolver()?.core_exports();
    core.symbols
        .get(name)
        .filter(|symbol| symbol.kind.denotes_type() && symbol.origin_module.is_some())
        .cloned()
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
    if let Some(member) = super::qualified_type(&written.segments, ctx, table) {
        if let TypeKind::Named(declared, origin) = table.get(member.0) {
            let args = complete_qualified(&written.segments, &[], ctx, table);
            if !args.is_empty() {
                return Type::generic_atom(declared, args, origin, table);
            }
        }
        return member;
    }
    let prim = resolve_primitive(&name_str, ctx, table);
    if !matches!(table.get(prim.0), TypeKind::Named(_, _)) {
        return prim;
    }

    if let Some(alias) = super::declared_alias(&written.segments, ctx, table) {
        return alias.expand(&[], ctx, table);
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
