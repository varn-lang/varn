use crate::inlinable::{body_inlinable, node_count, CallSite, PACKAGE_NODE_BUDGET};
use crate::walk::stmts_mut;
use crate::{
    BackendTy, FnId, PortableTable, Resolution, Span, TirExpr, TirExprKind, TirFunction, TirModule,
    TirStmt, TyTable,
};
use rustc_hash::FxHashMap;
use std::sync::Arc;
mod extractor;
pub use extractor::*;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct InlinePackage {
    pub functions: Vec<TirFunction>,
    pub identities: Vec<u64>,
    pub entry: u32,
    pub types: PortableTable,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ModuleTemplates {
    pub exports: Vec<(Arc<str>, Arc<InlinePackage>)>,
    pub constants: Vec<(Arc<str>, TirExpr)>,
    pub inert: bool,
}

impl ModuleTemplates {
    pub fn constant(&self, export: &str) -> Option<&TirExpr> {
        self.constants
            .iter()
            .find(|(name, _)| name.as_ref() == export)
            .map(|(_, literal)| literal)
    }

    pub fn package(&self, export: &str) -> Option<&Arc<InlinePackage>> {
        self.exports
            .iter()
            .find(|(name, _)| name.as_ref() == export)
            .map(|(_, package)| package)
    }
}

fn is_literal(kind: &TirExprKind) -> bool {
    matches!(
        kind,
        TirExprKind::IntLit(_)
            | TirExprKind::FloatLit(_)
            | TirExprKind::BoolLit(_)
            | TirExprKind::StrLit(_)
            | TirExprKind::CharLit(_)
    )
}

fn literal_assignment(stmt: &TirStmt) -> Option<(u32, &TirExpr)> {
    let TirStmt::Expr(TirExpr {
        kind: TirExprKind::Assign { target, value },
        ..
    }) = stmt
    else {
        return None;
    };
    let Resolution::GlobalSlot(slot) = target.res else {
        return None;
    };
    is_literal(&value.kind).then_some((slot, value))
}

fn visit_stmts(stmts: &[TirStmt], f: &mut dyn FnMut(&TirExpr)) {
    for stmt in stmts {
        match stmt {
            TirStmt::Expr(e) | TirStmt::Throw(e) => visit_expr(e, f),
            TirStmt::Let { init, .. } => init.iter().for_each(|e| visit_expr(e, f)),
            TirStmt::Return(value) => value.iter().for_each(|e| visit_expr(e, f)),
            TirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                visit_expr(cond, f);
                visit_stmts(then_body, f);
                visit_stmts(else_body, f);
            }
            TirStmt::Loop { cond, body } => {
                visit_expr(cond, f);
                visit_stmts(body, f);
            }
            TirStmt::Try {
                body, catch_body, ..
            } => {
                visit_stmts(body, f);
                visit_stmts(catch_body, f);
            }
            TirStmt::Break | TirStmt::Continue | TirStmt::NoMatch(_) | TirStmt::BuildClass(_) => {}
        }
    }
}

fn visit_expr(e: &TirExpr, f: &mut dyn FnMut(&TirExpr)) {
    f(e);
    if let TirExprKind::Seq { stmts, .. } = &e.kind {
        visit_stmts(stmts, f);
    }
    for child in crate::children::child_exprs(e) {
        visit_expr(child, f);
    }
}

fn module_constants(module: &TirModule) -> FxHashMap<u32, TirExpr> {
    let mut assignments: FxHashMap<u32, u32> = FxHashMap::default();
    let mut count = |e: &TirExpr| {
        if let TirExprKind::Assign { target, .. } = &e.kind
            && let Resolution::GlobalSlot(slot) = target.res
        {
            *assignments.entry(slot).or_insert(0) += 1;
        }
    };
    visit_stmts(&module.top_level.body, &mut count);
    for function in &module.functions {
        visit_stmts(&function.body, &mut count);
    }
    let mut constants = FxHashMap::default();
    for stmt in &module.top_level.body {
        if let Some((slot, literal)) = literal_assignment(stmt)
            && assignments.get(&slot) == Some(&1)
        {
            constants.insert(slot, literal.clone());
        }
    }
    constants
}

fn is_inert(module: &TirModule) -> bool {
    module
        .top_level
        .body
        .iter()
        .all(|stmt| literal_assignment(stmt).is_some())
        && !module.top_level.is_async
        && module.class_defs.is_empty()
        && module.exports.iter().all(|e| e.reexport_from.is_none())
        && module
            .imports
            .iter()
            .all(|import| import.is_type_only || !import.source.starts_with('.'))
}

fn free_function(module: &TirModule, name: &str) -> Option<FnId> {
    let mut found = module
        .functions
        .iter()
        .enumerate()
        .filter(|(_, f)| f.name.as_ref() == name && !f.has_this);
    let (index, _) = found.next()?;
    found.next().is_none().then_some(FnId(index as u32))
}

const INLINE_PREFIX: &str = "__inl";

pub(crate) fn inlined_name(identity: u64, original: &str) -> Arc<str> {
    Arc::from(format!(
        "{INLINE_PREFIX}{identity:016x}::{}",
        declared_name(original)
    ))
}

pub fn declared_name(name: &str) -> &str {
    name.strip_prefix(INLINE_PREFIX)
        .and_then(|rest| rest.split_once("::"))
        .map_or(name, |(_, base)| base)
}

fn placeholder(res: Resolution) -> TirExpr {
    TirExpr {
        kind: TirExprKind::NullLit,
        ty: BackendTy::Dynamic(crate::DynReason::Runtime),
        res,
        span: Span::EMPTY,
    }
}

pub(crate) fn stmt_types(stmts: &mut [TirStmt], f: &mut impl FnMut(&mut BackendTy)) {
    for stmt in stmts {
        match stmt {
            TirStmt::Let { ty, .. } => f(ty),
            TirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                stmt_types(then_body, f);
                stmt_types(else_body, f);
            }
            TirStmt::Loop { body, .. } => stmt_types(body, f),
            TirStmt::Try {
                body, catch_body, ..
            } => {
                stmt_types(body, f);
                stmt_types(catch_body, f);
            }
            TirStmt::Expr(_)
            | TirStmt::Return(_)
            | TirStmt::Break
            | TirStmt::Continue
            | TirStmt::Throw(_)
            | TirStmt::NoMatch(_)
            | TirStmt::BuildClass(_) => {}
        }
    }
}
