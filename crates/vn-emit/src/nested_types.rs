use std::cell::RefCell;
use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};
use vn_core::ast::{
    AstArena, ClassDecl, Decl, EnumDecl, ExprId, ExprKind, Program, StmtId, StmtKind,
};
use vn_tir::{BackendTy, DynReason, Resolution, Span, TirExpr, TirExprKind, TirStmt, TirUnOp};

use vn_sem::bind::BindResult;

pub(super) struct NestedTypes {
    slots: FxHashMap<Arc<str>, u32>,

    first_ordinal: u32,

    met: RefCell<Vec<(Arc<str>, TypeSource)>>,
}

#[derive(Clone, Copy)]
pub(super) enum TypeSource {
    Stmt(StmtId),
    Expr(ExprId),
}

pub(super) enum TypeBody<'a> {
    Class(&'a ClassDecl),
    Enum(&'a EnumDecl),
}

impl<'a> TypeBody<'a> {
    pub(super) fn of(decl: &'a Decl) -> Option<Self> {
        super::decl_classify::class_decl(decl)
            .map(TypeBody::Class)
            .or_else(|| super::decl_classify::enum_decl(decl).map(TypeBody::Enum))
    }
}

impl NestedTypes {
    pub(super) fn collect(
        bind: &BindResult,
        top_level: &FxHashSet<Arc<str>>,
        taken: &FxHashMap<Arc<str>, u32>,
        next_slot: u32,
        first_ordinal: u32,
    ) -> Self {
        let mut names: Vec<Arc<str>> = bind
            .type_members
            .classes
            .keys()
            .chain(bind.type_members.enums.keys())
            .chain(bind.sum_type_variants.keys())
            .filter(|n| !top_level.contains(n.as_ref()))
            .cloned()
            .collect();
        names.sort();
        names.dedup();
        let mut slots = FxHashMap::default();
        let mut next = next_slot;
        for name in names {
            let slot = match taken.get(&name) {
                Some(&s) => s,
                None => {
                    next += 1;
                    next - 1
                }
            };
            slots.insert(name, slot);
        }
        NestedTypes {
            slots,
            first_ordinal,
            met: RefCell::new(Vec::new()),
        }
    }

    pub(super) fn new_globals(&self, taken: &FxHashMap<Arc<str>, u32>) -> Vec<(Arc<str>, u32)> {
        let mut out: Vec<(Arc<str>, u32)> = self
            .slots
            .iter()
            .filter(|(n, _)| !taken.contains_key(n.as_ref()))
            .map(|(n, &s)| (n.clone(), s))
            .collect();
        out.sort_by_key(|(_, s)| *s);
        out
    }

    pub(super) fn slot(&self, name: &str) -> Option<u32> {
        self.slots.get(name).copied()
    }

    pub(super) fn declare(&self, name: &str, source: TypeSource) -> Option<TirStmt> {
        let slot = *self.slots.get(name)?;
        let mut met = self.met.borrow_mut();
        let ordinal = match met.iter().position(|(n, _)| n.as_ref() == name) {
            Some(i) => i,
            None => {
                met.push((Arc::from(name), source));
                met.len() - 1
            }
        };
        let global = TirExpr {
            kind: TirExprKind::Var,
            ty: BackendTy::Dynamic(DynReason::Declared),
            res: Resolution::GlobalSlot(slot),
            span: Span::EMPTY,
        };
        let unbuilt = TirExpr {
            kind: TirExprKind::Unary {
                op: TirUnOp::IsNull,
                operand: Box::new(global),
            },
            ty: BackendTy::Bool,
            res: Resolution::None,
            span: Span::EMPTY,
        };
        Some(TirStmt::If {
            cond: unbuilt,
            then_body: vec![TirStmt::BuildClass(self.first_ordinal + ordinal as u32)],
            else_body: vec![],
        })
    }

    pub(super) fn met<'a>(&self, arena: &'a AstArena) -> Vec<TypeBody<'a>> {
        self.met
            .borrow()
            .iter()
            .filter_map(|(_, source)| match *source {
                TypeSource::Stmt(s) => match &arena.stmt(s).kind {
                    StmtKind::Decl(d) => TypeBody::of(d),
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
                    | StmtKind::Break { .. }
                    | StmtKind::Continue { .. }
                    | StmtKind::Throw { .. }
                    | StmtKind::Try { .. }
                    | StmtKind::Using { .. }
                    | StmtKind::Labeled { .. }
                    | StmtKind::Debugger => None,
                },
                TypeSource::Expr(e) => class_expression(arena, e).map(TypeBody::Class),
            })
            .collect()
    }
}

pub(super) fn class_expression(arena: &AstArena, e: ExprId) -> Option<&ClassDecl> {
    if let ExprKind::ClassExpr { declaration } = &arena.expr(e).kind {
        Some(declaration)
    } else {
        None
    }
}

pub(super) fn top_level_types(
    program: &Program,
    arena: &AstArena,
    interner: &vn_core::AtomInterner,
    type_names: &FxHashMap<vn_core::ast::AstId, Arc<str>>,
) -> FxHashSet<Arc<str>> {
    let type_name = |d: &Decl| {
        super::decl_classify::class_decl(d)
            .and_then(|c| Some((c.id?, c.ast_id)))
            .or_else(|| super::decl_classify::enum_decl(d).map(|e| (e.id, e.ast_id)))
    };
    let mut out = FxHashSet::default();
    for &stmt in &program.body {
        let StmtKind::Decl(d) = &arena.stmt(stmt).kind else {
            continue;
        };
        let mut decls = vec![d.as_ref()];
        if let Some(ns) = super::decl_classify::namespace_decl(d) {
            decls.extend(super::namespaces::ns_nested_types(ns));
        }
        for (id, ast_id) in decls.into_iter().filter_map(type_name) {
            out.insert(super::namespace_scope::declared_name(
                type_names,
                ast_id,
                interner.resolve(id),
            ));
        }
    }
    out
}
