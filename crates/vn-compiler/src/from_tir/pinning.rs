use rustc_hash::FxHashSet;
use vn_tir::{Resolution, TirExpr, TirExprKind, TirStmt};

use crate::ssa::ir::SsaVar;
use vn_tir::children::child_exprs;

pub(super) fn register_var(slot: vn_tir::TirSlot) -> Option<SsaVar> {
    match slot {
        vn_tir::TirSlot::Param(i) => Some(SsaVar::Param(i)),
        vn_tir::TirSlot::Local(i) => Some(SsaVar::Local(i)),
        vn_tir::TirSlot::Capture(_) => None,
    }
}

pub(super) fn captured_vars(func: &vn_tir::TirFunction) -> FxHashSet<SsaVar> {
    use vn_tir::TirUpvalue;
    let mut out = FxHashSet::default();
    fn walk_expr(e: &TirExpr, out: &mut FxHashSet<SsaVar>) {
        if let TirExprKind::Closure { upvalues, .. } = &e.kind {
            for u in upvalues {
                match u {
                    TirUpvalue::ParentLocal(i) => {
                        out.insert(SsaVar::Local(*i));
                    }
                    TirUpvalue::ParentParam(i) => {
                        out.insert(SsaVar::Param(*i));
                    }
                    TirUpvalue::ParentUpvalue(_) => {}
                }
            }
        }
        if let TirExprKind::Seq { stmts, .. } = &e.kind {
            walk_body(stmts, out);
        }
        for c in child_exprs(e) {
            walk_expr(c, out);
        }
    }
    fn walk_body(body: &[TirStmt], out: &mut FxHashSet<SsaVar>) {
        for stmt in body {
            match stmt {
                TirStmt::Expr(e) | TirStmt::Throw(e) => walk_expr(e, out),
                TirStmt::Let { init: Some(e), .. } | TirStmt::Return(Some(e)) => walk_expr(e, out),
                TirStmt::If {
                    cond,
                    then_body,
                    else_body,
                } => {
                    walk_expr(cond, out);
                    walk_body(then_body, out);
                    walk_body(else_body, out);
                }
                TirStmt::Loop { cond, body } => {
                    walk_expr(cond, out);
                    walk_body(body, out);
                }
                TirStmt::Try {
                    body, catch_body, ..
                } => {
                    walk_body(body, out);
                    walk_body(catch_body, out);
                }
                TirStmt::Let { .. }
                | TirStmt::Return(_)
                | TirStmt::Break
                | TirStmt::NoMatch(_)
                | TirStmt::Continue
                | TirStmt::BuildClass(_) => {}
            }
        }
    }
    walk_body(&func.body, &mut out);
    out
}

pub(super) fn assigned_from_outside(body: &[TirStmt]) -> Vec<SsaVar> {
    #[derive(Default)]
    struct Assigned {
        targets: Vec<SsaVar>,
        declared: FxHashSet<SsaVar>,
    }
    fn note_target(e: &TirExpr, out: &mut Assigned) {
        if let TirExprKind::Var = &e.kind {
            match &e.res {
                Resolution::Local(id) => {
                    out.targets.push(SsaVar::Local(id.0));
                }
                Resolution::Param(i) => {
                    out.targets.push(SsaVar::Param(*i));
                }
                Resolution::None
                | Resolution::Upvalue(_)
                | Resolution::GlobalSlot(_)
                | Resolution::NativeGlobal(_)
                | Resolution::ModuleSlot { .. }
                | Resolution::FieldSlot(_)
                | Resolution::StaticField(_)
                | Resolution::InterfaceMember(_)
                | Resolution::RecordSlot(_)
                | Resolution::VtableSlot(_)
                | Resolution::DirectFn(_)
                | Resolution::Intrinsic(_)
                | Resolution::NativeOp(_)
                | Resolution::NativeDecode { .. }
                | Resolution::EnumVariant { .. }
                | Resolution::ByName { .. } => {}
            }
        }
    }
    fn scan_body(body: &[TirStmt], out: &mut Assigned) {
        for stmt in body {
            match stmt {
                TirStmt::Expr(e) | TirStmt::Throw(e) | TirStmt::Return(Some(e)) => {
                    scan_expr(e, out)
                }
                TirStmt::Let { local, init, .. } => {
                    out.declared.insert(SsaVar::Local(local.0));
                    if let Some(e) = init {
                        scan_expr(e, out);
                    }
                }
                TirStmt::If {
                    cond,
                    then_body,
                    else_body,
                } => {
                    scan_expr(cond, out);
                    scan_body(then_body, out);
                    scan_body(else_body, out);
                }
                TirStmt::Loop { cond, body } => {
                    scan_expr(cond, out);
                    scan_body(body, out);
                }
                TirStmt::Try {
                    body,
                    catch_local,
                    catch_body,
                } => {
                    out.declared.insert(SsaVar::Local(catch_local.0));
                    scan_body(body, out);
                    scan_body(catch_body, out);
                }
                TirStmt::Return(None)
                | TirStmt::Break
                | TirStmt::NoMatch(_)
                | TirStmt::Continue
                | TirStmt::BuildClass(_) => {}
            }
        }
    }
    fn scan_expr(e: &TirExpr, out: &mut Assigned) {
        if let TirExprKind::Assign { target, .. } = &e.kind {
            note_target(target, out);
        }
        if let TirExprKind::Seq { stmts, .. } = &e.kind {
            scan_body(stmts, out);
        }
        for c in child_exprs(e) {
            scan_expr(c, out);
        }
    }
    let mut found = Assigned::default();
    scan_body(body, &mut found);
    let mut seen = found.declared;
    found.targets.retain(|var| seen.insert(*var));
    found.targets
}
