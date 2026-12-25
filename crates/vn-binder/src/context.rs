use super::Binder;
use vn_sem::scope::ScopeId;
use vn_sem::types::{ClassMemberInfo, Type, TypeContext};

pub(crate) struct ScopedTypes<'b, 'r> {
    binder: &'b Binder<'r>,
    scope: ScopeId,
}

impl<'r> std::ops::Deref for ScopedTypes<'_, 'r> {
    type Target = Binder<'r>;

    fn deref(&self) -> &Binder<'r> {
        self.binder
    }
}

impl<'r> Binder<'r> {
    pub(crate) fn types_here(&self) -> ScopedTypes<'_, 'r> {
        self.types_at(self.current)
    }

    fn types_at(&self, scope: ScopeId) -> ScopedTypes<'_, 'r> {
        ScopedTypes {
            binder: self,
            scope,
        }
    }
}

impl TypeContext for ScopedTypes<'_, '_> {
    fn resolver(&self) -> Option<&dyn vn_sem::resolver::ImportResolver> {
        Some(self.resolver)
    }

    fn interner(&self) -> Option<&vn_core::AtomInterner> {
        Some(&self.interner)
    }

    fn ty_table(&self) -> Option<&vn_sem::types::CheckerTyTable> {
        Some(&self.ty_table)
    }

    fn ast_arena(&self) -> Option<&vn_core::ast::AstArena> {
        Some(self.ast_arena)
    }

    fn type_members(
        &self,
        kind: vn_sem::types::DeclKind,
        name: &str,
        origin: Option<&str>,
    ) -> Option<Vec<ClassMemberInfo>> {
        if let Some(origin) = origin
            && origin != self.source_file.as_ref()
            && let Some(rb) = self
                .resolver
                .module_bind(origin)
                .or_else(|| self.resolver.stdlib_bind(origin))
        {
            return rb.type_members.members(kind, name).cloned();
        }
        self.type_members.members(kind, name).cloned()
    }

    fn is_type_parameter(&self, name: &str) -> bool {
        let scope = self.scopes.get(self.scope);
        self.interner
            .get(name)
            .and_then(|atom| scope.resolve(atom, &self.scopes))
            .is_some_and(|id| self.arena.get(id).kind == vn_sem::symbol::SymbolKind::TypeParameter)
    }

    fn resolve_symbol(&self, name: &str) -> Option<Type> {
        let scope = self.scopes.get(self.scope);
        let atom = self.interner.get(name)?;
        let id = scope.resolve(atom, &self.scopes)?;
        self.arena.get(id).ty
    }

    fn generic_defaults(&self, name: &str) -> Option<Vec<(vn_core::Atom, Option<Type>)>> {
        let scope = self.scopes.get(self.scope);
        let atom = self.interner.get(name)?;
        let id = scope.resolve(atom, &self.scopes)?;
        self.arena.get(id).type_param_list(&self.interner)
    }

    fn declared_symbol(&self, name: &str, origin: Option<&str>) -> Option<vn_sem::symbol::Symbol> {
        if let Some(module) = origin.filter(|module| *module != self.source_file.as_ref()) {
            let owner = vn_sem::resolve::module_named(module, self.resolver)?;
            return Some(owner.arena.get(owner.type_symbol(name)?).clone());
        }
        Some(self.arena.get(*self.type_symbols.get(name)?).clone())
    }

    fn at_scope(&self, scope: ScopeId) -> Box<dyn TypeContext + '_> {
        Box::new(self.binder.types_at(scope))
    }

    fn symbol_origin(&self, name: &str) -> Option<vn_core::Atom> {
        let scope = self.scopes.get(self.scope);
        let atom = self.interner.get(name)?;
        let id = scope.resolve(atom, &self.scopes)?;
        self.arena.get(id).origin_module
    }

    fn symbol_kind(&self, name: &str) -> Option<vn_sem::symbol::SymbolKind> {
        let scope = self.scopes.get(self.scope);
        let atom = self.interner.get(name)?;
        let id = scope.resolve(atom, &self.scopes)?;
        Some(self.arena.get(id).kind)
    }

    fn source_file(&self) -> Option<&str> {
        Some(self.source_file.as_ref())
    }

    fn alias_symbol(&self, name: &str) -> Option<&vn_sem::symbol::Symbol> {
        let scope = self.scopes.get(self.scope);
        let atom = self.interner.get(name)?;
        let id = scope.resolve(atom, &self.scopes)?;
        Some(self.arena.get(id)).filter(|symbol| symbol.is_generic_alias())
    }
}
