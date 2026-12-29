use super::contexts::AliasSubstitutionContext;
use super::qualified::{module_named, text};
use super::resolve_type_node;
use crate::bind::{BindResult, BindView};
use crate::scope::ScopeId;
use crate::symbol::Symbol;
use crate::types::{CheckerTyTable, Type, TypeContext};
use std::sync::Arc;
use vn_core::ast::TypeNode;
use vn_core::TypeKind;

const MAX_ALIAS_EXPANSION: usize = 64;

pub type TypeParamList = Vec<(vn_core::Atom, Option<Type>)>;

pub struct DeclaredAlias {
    params: Vec<String>,
    node: TypeNode,
    accepted: TypeParamList,
    scope: ScopeId,
    home: Option<Arc<BindResult>>,
}

pub fn declared_alias(
    segments: &[Arc<str>],
    ctx: Option<&dyn TypeContext>,
    table: &mut CheckerTyTable,
) -> Option<DeclaredAlias> {
    let ctx = ctx?;
    if let [name] = segments {
        let symbol = ctx.alias_symbol(name)?;
        let home = symbol
            .origin_module
            .and_then(|origin| text(origin, ctx, table))
            .and_then(|module| foreign_module(&module, ctx));
        return DeclaredAlias::of(symbol, home, ctx);
    }
    if let Some((module, name)) = wildcard_member(segments, ctx, table) {
        let exports = ctx.resolver()?.exports_of(&module);
        let symbol = exports.get(name.as_ref())?;
        let declared_in = symbol
            .origin_module
            .and_then(|origin| text(origin, ctx, table))
            .unwrap_or(module);
        return DeclaredAlias::of(symbol, foreign_module(&declared_in, ctx), ctx);
    }
    let (name, origin) = qualified_name(segments, ctx, table)?;
    let symbol = ctx.declared_symbol(&name, origin.as_deref())?;
    let home = origin.and_then(|module| foreign_module(&module, ctx));
    DeclaredAlias::of(&symbol, home, ctx)
}

pub fn declared_type_params(
    segments: &[Arc<str>],
    ctx: Option<&dyn TypeContext>,
    table: &mut CheckerTyTable,
) -> Option<TypeParamList> {
    if let [name] = segments {
        return accepted_by(name, ctx?);
    }
    if let Some(alias) = declared_alias(segments, ctx, table) {
        return (!alias.accepted.is_empty()).then_some(alias.accepted);
    }
    let (name, origin) = qualified_name(segments, ctx?, table)?;
    params_of(&name, origin.as_deref(), ctx?, table)
}

pub fn params_of(
    name: &str,
    origin: Option<&str>,
    ctx: &dyn TypeContext,
    table: &mut CheckerTyTable,
) -> Option<TypeParamList> {
    let symbol = ctx.declared_symbol(name, origin)?;
    let home = origin.and_then(|module| foreign_module(module, ctx));
    let interner = match &home {
        Some(home) => &home.interner,
        None => ctx.interner()?,
    };
    let mut params = symbol.type_param_list(interner)?;
    if let Some(home) = &home {
        for default in params
            .iter_mut()
            .filter_map(|(_, default)| default.as_mut())
        {
            *default = crate::rehome::rehome_ty_with_origin(*default, home, table);
        }
    }
    Some(params)
}

pub(super) fn accepted_by(name: &str, ctx: &dyn TypeContext) -> Option<TypeParamList> {
    if ctx
        .symbol_kind(name)
        .is_some_and(|kind| !kind.denotes_type())
        && let Some(core) = super::nominal::core_type(name, ctx)
    {
        return core.type_param_list(ctx.interner()?);
    }
    ctx.generic_defaults(name)
}

fn qualified_name(
    segments: &[Arc<str>],
    ctx: &dyn TypeContext,
    table: &mut CheckerTyTable,
) -> Option<(Arc<str>, Option<Arc<str>>)> {
    let found = super::qualified_type(segments, Some(ctx), table)?;
    let TypeKind::Named(name, origin) = table.get(found.0) else {
        return None;
    };
    Some((
        text(name, ctx, table)?,
        origin.and_then(|origin| text(origin, ctx, table)),
    ))
}

fn foreign_module(module: &str, ctx: &dyn TypeContext) -> Option<Arc<BindResult>> {
    if ctx.source_file() == Some(module) {
        return None;
    }
    module_named(module, ctx.resolver()?)
}

impl DeclaredAlias {
    fn of(symbol: &Symbol, home: Option<Arc<BindResult>>, ctx: &dyn TypeContext) -> Option<Self> {
        let symbol = match &home {
            Some(home) => home.alias_declared_at(symbol.offset)?,
            None => symbol,
        };
        let node = symbol.alias_node.as_deref()?.clone();
        let interner = match &home {
            Some(home) => &home.interner,
            None => ctx.interner()?,
        };
        Some(DeclaredAlias {
            params: symbol
                .type_params
                .iter()
                .map(|param| interner.resolve(*param).to_string())
                .collect(),
            node,
            accepted: symbol.type_param_list(interner).unwrap_or_default(),
            scope: symbol.alias_scope,
            home,
        })
    }

    pub(super) fn expand(
        self,
        given: &[Type],
        ctx: Option<&dyn TypeContext>,
        table: &mut CheckerTyTable,
    ) -> Type {
        let depth = ctx.map_or(0, |c| c.alias_expansion_depth());
        let args = complete_with(&self.accepted, given, table);
        if args.len() != self.params.len() || depth >= MAX_ALIAS_EXPANSION {
            return Type::Error;
        }
        let Some(ctx) = ctx else {
            return Type::Error;
        };
        let declared_at: Box<dyn TypeContext + '_> = match (self.home.as_deref(), ctx.resolver()) {
            (Some(home), Some(resolver)) => Box::new(BindView::new(home, resolver).at(self.scope)),
            (Some(_), None) | (None, _) => ctx.at_scope(self.scope),
        };
        let substituted = AliasSubstitutionContext {
            inner: Some(declared_at.as_ref()),
            params: self.params,
            args,
            depth: depth + 1,
        };
        resolve_type_node(&self.node, Some(&substituted), table)
    }
}

pub fn complete_with(
    accepted: &[(vn_core::Atom, Option<Type>)],
    given: &[Type],
    table: &mut CheckerTyTable,
) -> Vec<Type> {
    let mut mapping: rustc_hash::FxHashMap<vn_core::Atom, Type> = accepted
        .iter()
        .map(|(param, _)| *param)
        .zip(given.iter().copied())
        .collect();
    let mut args = given.to_vec();
    for (param, default) in accepted.iter().skip(given.len()) {
        let Some(default) = default else {
            return given.to_vec();
        };
        let filled = default.map_generics(&mapping, table);
        mapping.insert(*param, filled);
        args.push(filled);
    }
    args
}

fn wildcard_member(
    segments: &[Arc<str>],
    ctx: &dyn TypeContext,
    table: &CheckerTyTable,
) -> Option<(Arc<str>, Arc<str>)> {
    let [root, name] = segments else {
        return None;
    };
    let TypeKind::Named(scope, origin) = table.get(ctx.resolve_symbol(root)?.0) else {
        return None;
    };
    if text(scope, ctx, table)?.as_ref() != vn_core::well_known::WILDCARD_MODULE {
        return None;
    }
    Some((text(origin?, ctx, table)?, name.clone()))
}
