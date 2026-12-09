use super::binder_types::type_children;
use super::Binder;
use rustc_hash::FxHashSet;
use vn_core::ast::{Decl, ExportDecl, StmtId, StmtKind, TypeAliasDecl, TypeNode};
use vn_core::{Atom, TypeKind};

impl<'r> Binder<'r> {
    pub(crate) fn hoist_type_aliases(&mut self, stmts: &[StmtId]) -> FxHashSet<StmtId> {
        let arena = self.ast_arena;
        let mut aliases: Vec<(StmtId, &'r TypeAliasDecl)> = Vec::new();
        let mut imports: Vec<StmtId> = Vec::new();
        for &stmt in stmts {
            let StmtKind::Decl(decl) = &arena.stmt(stmt).kind else {
                continue;
            };
            if let Decl::Import(_) = &**decl {
                imports.push(stmt);
            } else if let Some(alias) = declared_alias(decl) {
                aliases.push((stmt, alias));
            }
        }
        let mut bound = FxHashSet::default();
        if aliases.is_empty() {
            return bound;
        }
        for stmt in imports {
            self.bind_stmt(stmt);
            bound.insert(stmt);
        }
        for at in 0..aliases.len() {
            self.bind_alias_after_dependencies(at, &aliases, &mut bound);
        }
        bound
    }

    fn bind_alias_after_dependencies(
        &mut self,
        at: usize,
        aliases: &[(StmtId, &'r TypeAliasDecl)],
        bound: &mut FxHashSet<StmtId>,
    ) {
        let (stmt, alias) = aliases[at];
        if !bound.insert(stmt) {
            return;
        }
        let mut named = FxHashSet::default();
        named_types(&alias.alias, &mut named);
        for (dependency, (_, other)) in aliases.iter().enumerate() {
            if named.contains(&other.id) {
                self.bind_alias_after_dependencies(dependency, aliases, bound);
            }
        }
        self.bind_stmt(stmt);
    }
}

fn declared_alias(decl: &Decl) -> Option<&TypeAliasDecl> {
    if let Decl::TypeAlias(alias) = decl {
        return Some(alias);
    }
    if let Decl::Export(ExportDecl::Decl { declaration, .. }) = decl {
        return declared_alias(declaration);
    }
    None
}

fn named_types(node: &TypeNode, out: &mut FxHashSet<Atom>) {
    if let TypeKind::Named(path, ()) | TypeKind::Generic(path, _, ()) = &node.kind {
        out.insert(path.root());
    }
    for child in type_children(node) {
        named_types(child, out);
    }
}
