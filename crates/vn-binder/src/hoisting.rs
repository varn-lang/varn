use super::binder_types::type_children;
use super::Binder;
use rustc_hash::FxHashSet;
use vn_core::ast::{Decl, ExportDecl, StmtId, StmtKind, TypeAliasDecl, TypeNode};
use vn_core::{Atom, TypeKind};

impl<'r> Binder<'r> {
    pub(crate) fn announce_types(&mut self, stmts: &[StmtId]) {
        let arena = self.ast_arena;
        let names = stmts
            .iter()
            .filter_map(|&stmt| match &arena.stmt(stmt).kind {
                StmtKind::Decl(decl) => declared_type(decl),
                StmtKind::Block { .. }
                | StmtKind::If { .. }
                | StmtKind::While { .. }
                | StmtKind::DoWhile { .. }
                | StmtKind::For { .. }
                | StmtKind::ForOf { .. }
                | StmtKind::Try { .. }
                | StmtKind::Expr { .. }
                | StmtKind::Return { .. }
                | StmtKind::Throw { .. }
                | StmtKind::Using { .. }
                | StmtKind::Empty
                | StmtKind::Error
                | StmtKind::Break
                | StmtKind::Continue => None,
            });
        let scope = self.current;
        self.announced_types.extend(names.map(|name| (scope, name)));
    }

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

fn declared_type(decl: &Decl) -> Option<Atom> {
    match decl {
        Decl::Class(class) => class.id,
        Decl::Interface(interface) => Some(interface.id),
        Decl::TypeAlias(alias) => Some(alias.id),
        Decl::Enum(declared) => Some(declared.id),
        Decl::Export(ExportDecl::Decl { declaration, .. }) => declared_type(declaration),
        Decl::Export(_)
        | Decl::Variable(_)
        | Decl::Function(_)
        | Decl::Namespace(_)
        | Decl::Import(_)
        | Decl::Extension(_) => None,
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
