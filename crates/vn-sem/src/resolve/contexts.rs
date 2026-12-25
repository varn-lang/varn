use crate::types::{CheckerTyTable, Type, TypeContext};

pub(super) struct AliasSubstitutionContext<'a> {
    pub(super) inner: Option<&'a dyn TypeContext>,
    pub(super) params: Vec<String>,
    pub(super) args: Vec<Type>,
    pub(super) depth: usize,
}

impl AliasSubstitutionContext<'_> {
    fn binds_type_param(&self, name: &str) -> bool {
        self.params.iter().any(|p| p == name)
    }
}

impl TypeContext for AliasSubstitutionContext<'_> {
    fn alias_expansion_depth(&self) -> usize {
        self.depth
    }

    fn is_type_parameter(&self, name: &str) -> bool {
        !self.binds_type_param(name) && self.inner.is_some_and(|c| c.is_type_parameter(name))
    }

    fn resolver(&self) -> Option<&dyn crate::resolver::ImportResolver> {
        self.inner.and_then(|c| c.resolver())
    }

    fn interner(&self) -> Option<&vn_core::AtomInterner> {
        self.inner.and_then(|c| c.interner())
    }

    fn ty_table(&self) -> Option<&CheckerTyTable> {
        self.inner.and_then(|c| c.ty_table())
    }

    fn ast_arena(&self) -> Option<&vn_core::ast::AstArena> {
        None
    }

    fn resolve_symbol(&self, name: &str) -> Option<Type> {
        if let Some(pos) = self.params.iter().position(|p| p == name) {
            return Some(self.args[pos]);
        }
        self.inner.and_then(|c| c.resolve_symbol(name))
    }

    fn generic_defaults(&self, name: &str) -> Option<Vec<(vn_core::Atom, Option<Type>)>> {
        self.inner.and_then(|c| c.generic_defaults(name))
    }

    fn declared_symbol(&self, name: &str, origin: Option<&str>) -> Option<crate::symbol::Symbol> {
        self.inner.and_then(|c| c.declared_symbol(name, origin))
    }

    fn at_scope(&self, scope: crate::scope::ScopeId) -> Box<dyn TypeContext + '_> {
        match self.inner {
            Some(inner) => inner.at_scope(scope),
            None => Box::new(AliasSubstitutionContext {
                inner: None,
                params: Vec::new(),
                args: Vec::new(),
                depth: self.depth,
            }),
        }
    }

    fn symbol_origin(&self, name: &str) -> Option<vn_core::Atom> {
        self.inner.and_then(|c| c.symbol_origin(name))
    }

    fn symbol_kind(&self, name: &str) -> Option<crate::symbol::SymbolKind> {
        if self.binds_type_param(name) {
            return Some(crate::symbol::SymbolKind::TypeParameter);
        }
        self.inner.and_then(|c| c.symbol_kind(name))
    }

    fn type_members(
        &self,
        kind: crate::types::DeclKind,
        name: &str,
        origin: Option<&str>,
    ) -> Option<Vec<crate::types::ClassMemberInfo>> {
        self.inner.and_then(|c| c.type_members(kind, name, origin))
    }

    fn source_file(&self) -> Option<&str> {
        self.inner.and_then(|c| c.source_file())
    }

    fn alias_symbol(&self, name: &str) -> Option<&crate::symbol::Symbol> {
        if self.binds_type_param(name) {
            return None;
        }
        self.inner.and_then(|c| c.alias_symbol(name))
    }
}
