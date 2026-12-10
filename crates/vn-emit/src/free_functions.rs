use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use vn_core::ast::{AstArena, FunctionDecl, Param, Pattern, Program, StmtKind};
use vn_core::{Atom, AtomInterner};

pub(super) fn param_name(p: &Param, interner: &AtomInterner) -> Arc<str> {
    match &p.pattern {
        Pattern::Identifier { name, .. } => Arc::from(interner.resolve(*name)),
        Pattern::Array { .. }
        | Pattern::Object { .. }
        | Pattern::Assignment { .. }
        | Pattern::Rest { .. } => Arc::from(vn_core::TokenKind::Placeholder.as_str()),
    }
}

pub(super) struct FreeFunctions<'a> {
    pub(super) list: Vec<(&'a FunctionDecl, Option<Arc<str>>)>,
    pub(super) index: FxHashMap<Atom, (u32, u32)>,
    pub(super) scoped: FxHashMap<Arc<str>, (u32, u32)>,
    pub(super) scoped_direct: FxHashMap<Arc<str>, (u32, u32)>,
    pub(super) decorated: FxHashSet<Atom>,
    pub(super) typed: FxHashSet<u32>,
}

pub(super) fn collect_free_functions<'a>(
    program: &Program,
    ast_arena: &'a AstArena,
    interner: &'a AtomInterner,
) -> FreeFunctions<'a> {
    use super::decl_classify::{free_function, namespace_decl};
    use vn_core::ast::NamespaceDecl;
    fn ns_member_fns<'a>(
        ns: &'a NamespaceDecl,
        outer: Option<&str>,
        interner: &AtomInterner,
        out: &mut Vec<(&'a FunctionDecl, Option<Arc<str>>)>,
    ) {
        let ns_name = super::namespaces::scoped_name(outer, interner.resolve(ns.id));
        for m in &ns.body {
            let inner = match m {
                vn_core::ast::Decl::Export(vn_core::ast::ExportDecl::Decl {
                    declaration, ..
                }) => declaration.as_ref(),
                other @ vn_core::ast::Decl::Variable(_)
                | other @ vn_core::ast::Decl::Function(_)
                | other @ vn_core::ast::Decl::Class(_)
                | other @ vn_core::ast::Decl::Interface(_)
                | other @ vn_core::ast::Decl::TypeAlias(_)
                | other @ vn_core::ast::Decl::Enum(_)
                | other @ vn_core::ast::Decl::Namespace(_)
                | other @ vn_core::ast::Decl::Import(_)
                | other @ vn_core::ast::Decl::Export(_)
                | other @ vn_core::ast::Decl::Extension(_) => other,
            };
            match inner {
                vn_core::ast::Decl::Function(f) => out.push((f, Some(ns_name.clone()))),
                vn_core::ast::Decl::Namespace(inner_ns) => {
                    ns_member_fns(inner_ns, Some(&ns_name), interner, out)
                }
                vn_core::ast::Decl::Variable(_)
                | vn_core::ast::Decl::Class(_)
                | vn_core::ast::Decl::Interface(_)
                | vn_core::ast::Decl::TypeAlias(_)
                | vn_core::ast::Decl::Enum(_)
                | vn_core::ast::Decl::Import(_)
                | vn_core::ast::Decl::Export(_)
                | vn_core::ast::Decl::Extension(_) => {}
            }
        }
    }
    let mut free_fns: Vec<(&FunctionDecl, Option<Arc<str>>)> = program
        .body
        .iter()
        .filter_map(|&s| match &ast_arena.stmt(s).kind {
            StmtKind::Decl(d) => free_function(d).map(|f| (f, None)),
            StmtKind::Block { .. }
            | StmtKind::Empty
            | StmtKind::Expr { .. }
            | StmtKind::Error
            | StmtKind::If { .. }
            | StmtKind::While { .. }
            | StmtKind::DoWhile { .. }
            | StmtKind::For { .. }
            | StmtKind::ForIn { .. }
            | StmtKind::Return { .. }
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Throw { .. }
            | StmtKind::Try { .. }
            | StmtKind::Using { .. } => None,
        })
        .collect();
    for &stmt in &program.body {
        let StmtKind::Decl(d) = &ast_arena.stmt(stmt).kind else {
            continue;
        };
        if let Some(ns) = namespace_decl(d) {
            ns_member_fns(ns, None, interner, &mut free_fns);
        }
    }
    let mut fn_index: FxHashMap<Atom, (u32, u32)> = FxHashMap::default();
    let mut scoped: FxHashMap<Arc<str>, (u32, u32)> = FxHashMap::default();
    for (i, (f, ns)) in free_fns.iter().enumerate() {
        let hidden = u32::from(takes_type_args(f, ast_arena, interner));
        let entry = (i as u32, f.params.len() as u32 + hidden);
        match ns {
            Some(ns) => {
                let key = super::namespaces::scoped_name(Some(ns), interner.resolve(f.id));
                scoped.entry(key).or_insert(entry);
            }
            None => {
                fn_index.entry(f.id).or_insert(entry);
            }
        }
    }
    let wrapped = |f: &FunctionDecl| {
        f.decorators
            .iter()
            .any(|d| !vn_core::ast::decorators::is_builtin(ast_arena, interner, d))
    };
    let scoped_direct: FxHashMap<Arc<str>, (u32, u32)> = free_fns
        .iter()
        .filter(|(f, _)| !wrapped(f))
        .filter_map(|(f, ns)| {
            let key = super::namespaces::scoped_name(Some(ns.as_deref()?), interner.resolve(f.id));
            scoped.get(&key).map(|entry| (key, *entry))
        })
        .collect();
    let decorated_fns: FxHashSet<Atom> = free_fns
        .iter()
        .filter(|(f, ns)| {
            ns.is_none()
                && f.decorators
                    .iter()
                    .any(|d| !vn_core::ast::decorators::is_builtin(ast_arena, interner, d))
        })
        .map(|(f, _)| f.id)
        .collect();
    let typed = free_fns
        .iter()
        .enumerate()
        .filter(|(_, (f, _))| takes_type_args(f, ast_arena, interner))
        .map(|(i, _)| i as u32)
        .collect();
    FreeFunctions {
        typed,
        list: free_fns,
        index: fn_index,
        scoped,
        scoped_direct,
        decorated: decorated_fns,
    }
}

pub(crate) fn takes_type_args(
    f: &FunctionDecl,
    ast_arena: &AstArena,
    interner: &vn_core::AtomInterner,
) -> bool {
    !f.type_params.is_empty()
        && !f.modifiers.is_declare
        && !f.params.iter().any(|p| p.is_rest)
        && f.decorators
            .iter()
            .all(|d| vn_core::ast::decorators::is_builtin(ast_arena, interner, d))
        && !vn_core::ast::decorators::match_builtin(ast_arena, interner, &f.decorators)
            .into_iter()
            .any(|m| {
                matches!(
                    m.result,
                    Some(Ok(vn_core::ast::decorators::BuiltinDecorator::Parallel))
                )
            })
}
