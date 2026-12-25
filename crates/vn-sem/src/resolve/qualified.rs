use crate::types::{CheckerTyTable, ClassMemberKind, Type, TypeContext};
use std::sync::Arc;
use vn_core::TypeKind;

pub fn qualified_type(
    segments: &[Arc<str>],
    ctx: Option<&dyn TypeContext>,
    table: &mut CheckerTyTable,
) -> Option<Type> {
    let ctx = ctx?;
    let (root, rest) = segments.split_first()?;
    if rest.is_empty() {
        return None;
    }
    let mut ty = ctx.resolve_symbol(root)?;
    let mut origin = ctx
        .symbol_origin(root)
        .and_then(|a| text(a, ctx, table))
        .or_else(|| ctx.source_file().map(Arc::from));
    for segment in rest {
        let TypeKind::Named(scope, declared_in) = table.get(ty.0) else {
            return None;
        };
        let scope = text(scope, ctx, table)?;
        origin = declared_in.and_then(|a| text(a, ctx, table)).or(origin);
        if scope.as_ref() == vn_core::well_known::WILDCARD_MODULE {
            ty = exported_type(origin.as_deref()?, segment, ctx, table)?;
            continue;
        }
        let members =
            ctx.type_members(crate::types::DeclKind::Namespace, &scope, origin.as_deref())?;
        let member = members
            .into_iter()
            .find(|m| m.name.as_ref() == segment.as_ref())?;
        ty = match member.kind {
            ClassMemberKind::Type(_) => {
                Type::named_with_origin(format!("{scope}::{segment}"), origin.clone(), table)
            }
            ClassMemberKind::Property => member.ty,
            ClassMemberKind::Constructor
            | ClassMemberKind::Method
            | ClassMemberKind::Function
            | ClassMemberKind::Variable
            | ClassMemberKind::Getter
            | ClassMemberKind::Setter => return None,
        };
    }
    Some(ty)
}

fn exported_type(
    module: &str,
    name: &str,
    ctx: &dyn TypeContext,
    table: &mut CheckerTyTable,
) -> Option<Type> {
    let exports = ctx.resolver()?.exports_of(module);
    let symbol = exports.get(name)?;
    if !symbol.kind.denotes_type() && symbol.kind != crate::symbol::SymbolKind::Namespace {
        return None;
    }
    if symbol.kind == crate::symbol::SymbolKind::TypeAlias && !symbol.type_params.is_empty() {
        return None;
    }
    let ty = crate::rehome::rehome_ty(symbol.ty?, &exports.table, table);
    let origin = symbol
        .origin_module
        .unwrap_or_else(|| table.intern_name(module));
    Some(ty.with_origin(origin, table))
}

pub fn module_named(
    module: &str,
    resolver: &dyn crate::resolver::ImportResolver,
) -> Option<Arc<crate::bind::BindResult>> {
    resolver
        .module_bind(module)
        .or_else(|| resolver.stdlib_bind(module))
}

pub(super) fn text(
    atom: vn_core::Atom,
    ctx: &dyn TypeContext,
    table: &CheckerTyTable,
) -> Option<Arc<str>> {
    table
        .name(atom)
        .map(Arc::from)
        .or_else(|| {
            ctx.interner()
                .and_then(|i| i.try_resolve(atom))
                .map(Arc::from)
        })
        .or_else(|| ctx.atom_text(atom).map(Arc::from))
}
