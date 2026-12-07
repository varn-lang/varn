use super::context::{FnEmitter, PendingDispose};
use super::finally_splice;
use std::sync::Arc;
use vn_core::ast::StmtId;
use vn_tir::{BackendTy, DynReason, Resolution, Span, TirExpr, TirExprKind, TirStmt};

pub(crate) struct DisposalGuard {
    start: usize,
    resources: Vec<PendingDispose>,
}

impl<'a> FnEmitter<'a> {
    pub(crate) fn open_disposal_frame(&mut self) {
        self.disposables.push(Vec::new());
    }

    pub(crate) fn lower_guarded_stmt(
        &mut self,
        stmt: StmtId,
        out: &mut Vec<TirStmt>,
        guards: &mut Vec<DisposalGuard>,
    ) {
        let mark = self.disposables.last().map_or(0, Vec::len);
        out.extend(self.lower_stmt_as_block(stmt));
        let Some(frame) = self.disposables.last_mut() else {
            return;
        };
        let resources = frame.split_off(mark);
        if !resources.is_empty() {
            guards.push(DisposalGuard {
                start: out.len(),
                resources,
            });
        }
    }

    pub(crate) fn close_disposal_frame(
        &mut self,
        mut out: Vec<TirStmt>,
        guards: Vec<DisposalGuard>,
    ) -> Vec<TirStmt> {
        self.disposables.pop();
        for guard in guards.into_iter().rev() {
            let rest = out.split_off(guard.start);
            out.extend(self.guard_with_disposal(rest, guard.resources));
        }
        out
    }

    fn guard_with_disposal(
        &mut self,
        rest: Vec<TirStmt>,
        resources: Vec<PendingDispose>,
    ) -> Vec<TirStmt> {
        let release = self.release_statements(resources);
        if rest.is_empty() {
            return release;
        }
        let error_ty = BackendTy::Dynamic(DynReason::Runtime);
        let error_local = self.fresh_local(error_ty);
        let rethrow = TirStmt::Throw(TirExpr {
            kind: TirExprKind::Var,
            ty: error_ty,
            res: Resolution::Local(error_local),
            span: Span::EMPTY,
        });
        let body = finally_splice::splice_finally_before_exits(rest, &release, &mut |ty| {
            self.fresh_local(ty)
        });
        let catch_body = finally_splice::splice_finally_before_exits_and_throw(
            vec![rethrow],
            &release,
            &mut |ty| self.fresh_local(ty),
        );
        let mut out = vec![TirStmt::Try {
            body,
            catch_local: error_local,
            catch_body,
        }];
        out.extend(release);
        out
    }

    fn release_statements(&mut self, resources: Vec<PendingDispose>) -> Vec<TirStmt> {
        let mut out = Vec::new();
        for pending in resources.into_iter().rev() {
            let name: Arc<str> = Arc::from(if pending.is_async {
                vn_core::well_known::ASYNC_DISPOSE_METHOD
            } else {
                vn_core::well_known::DISPOSE_METHOD
            });
            let res = self.method_resolution(pending.resource.ty, &name, 0, true, false);
            let result = if pending.is_async {
                BackendTy::Task(self.tt.intern(BackendTy::Void))
            } else {
                BackendTy::Void
            };
            let call = TirExpr {
                kind: TirExprKind::MethodCall {
                    recv: Box::new(pending.resource),
                    name,
                    args: vec![],
                },
                ty: result,
                res,
                span: Span::EMPTY,
            };
            if pending.is_async {
                if self.top_level {
                    self.saw_await = true;
                }
                out.push(TirStmt::Expr(TirExpr {
                    kind: TirExprKind::Await {
                        future: Box::new(call),
                    },
                    ty: BackendTy::Void,
                    res: Resolution::None,
                    span: Span::EMPTY,
                }));
            } else {
                out.push(TirStmt::Expr(call));
            }
        }
        out
    }
}
