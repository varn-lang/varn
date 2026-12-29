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

impl ScopedTypes<'_, '_> {
    fn visible(&self, name: &str) -> Option<vn_sem::symbol::SymbolId> {
        let atom = self.interner.get(name)?;
        let mut at = Some(self.scope);
        while let Some(scope_id) = at {
            let scope = self.scopes.get(scope_id);
            let found = scope.lookup(atom);
            if self.announced_types.contains(&(scope_id, atom)) {
                return found.filter(|id| self.is_declared_here(*id));
            }
            if found.is_some() {
                return found;
            }
            at = scope.parent;
        }
        None
    }

    fn is_declared_here(&self, id: vn_sem::symbol::SymbolId) -> bool {
        self.arena
            .get(id)
            .origin_module
            .is_none_or(|origin| self.interner.resolve(origin) == self.source_file.as_ref())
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
        self.visible(name)
            .is_some_and(|id| self.arena.get(id).kind == vn_sem::symbol::SymbolKind::TypeParameter)
    }

    fn resolve_symbol(&self, name: &str) -> Option<Type> {
        let id = self.visible(name)?;
        self.arena.get(id).ty
    }

    fn generic_defaults(&self, name: &str) -> Option<Vec<(vn_core::Atom, Option<Type>)>> {
        let id = self.visible(name)?;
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
        let id = self.visible(name)?;
        self.arena.get(id).origin_module
    }

    fn symbol_kind(&self, name: &str) -> Option<vn_sem::symbol::SymbolKind> {
        let id = self.visible(name)?;
        Some(self.arena.get(id).kind)
    }

    fn source_file(&self) -> Option<&str> {
        Some(self.source_file.as_ref())
    }

    fn alias_symbol(&self, name: &str) -> Option<&vn_sem::symbol::Symbol> {
        let id = self.visible(name)?;
        Some(self.arena.get(id)).filter(|symbol| symbol.is_generic_alias())
    }
}
