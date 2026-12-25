use super::context::FnEmitter;
use super::finally_splice;
use std::sync::Arc;
use vn_core::ast::{Pattern, StmtId};
use vn_tir::{BackendTy, DynReason, Resolution, Span, TirExpr, TirExprKind, TirStmt};

impl<'a> FnEmitter<'a> {
    pub(super) fn type_test_of_name(&mut self, value: TirExpr, name: &str) -> TirExpr {
        let span = value.span;
        if let Some(class) = self.class_named(name) {
            return TirExpr {
                kind: TirExprKind::TypeTest {
                    value: Box::new(value),
                    class,
                },
                ty: BackendTy::Bool,
                res: Resolution::None,
                span,
            };
        }
        let rhs = TirExpr {
            kind: TirExprKind::Var,
            ty: BackendTy::Dynamic(DynReason::Runtime),
            res: self.resolve_name(name),
            span,
        };
        TirExpr {
            kind: TirExprKind::DynamicTypeTest {
                value: Box::new(value),
                class: Box::new(rhs),
            },
            ty: BackendTy::Bool,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_try(
        &mut self,
        block: StmtId,
        catches: &[vn_core::ast::CatchClause],
        finally: Option<StmtId>,
    ) -> Vec<TirStmt> {
        let body = self.lower_stmt_as_block(block);
        let dyn_ty = BackendTy::Dynamic(DynReason::Runtime);

        let handlers_end = catches.last().map_or(self.cursor, |c| {
            self.ast_arena.stmt(c.body).range.end.offset
        });
        self.open_scope();
        let catch_local = self.bind_local(Arc::from("<catch>"), dyn_ty);
        let e_var = |span: Span| TirExpr {
            kind: TirExprKind::Var,
            ty: dyn_ty,
            res: Resolution::Local(catch_local),
            span,
        };
        let lower_clause = |this: &mut Self, c: &vn_core::ast::CatchClause| -> Vec<TirStmt> {
            let end = this.ast_arena.stmt(c.body).range.end.offset;
            this.cursor = this.ast_arena.stmt(c.body).range.start.offset;
            this.open_scope();
            let mut out = Vec::new();
            if let Some(Pattern::Identifier { name, range, .. }) = &c.param
                && this.m.interner.resolve(*name) != "<catch>"
            {
                let ty = this.declared_ty(range.start.offset).unwrap_or(dyn_ty);
                let alias = this.bind_local(Arc::from(this.m.interner.resolve(*name)), ty);
                out.push(TirStmt::Let {
                    local: alias,
                    ty,
                    init: Some(e_var(Span::EMPTY)),
                });
            }
            out.extend(this.lower_stmt_as_block(c.body));
            this.close_scope(end);
            out
        };
        let typed: Vec<&vn_core::ast::CatchClause> =
            catches.iter().filter(|c| c.type_ann.is_some()).collect();
        let catch_all = catches.iter().find(|c| c.type_ann.is_none());
        let mut chain: Vec<TirStmt> = match catch_all {
            Some(c) => lower_clause(self, c),
            None => vec![TirStmt::Throw(e_var(Span::EMPTY))],
        };
        for c in typed.iter().rev() {
            let annotation = c.type_ann.as_ref().unwrap();
            let cond = self.holds_annotation(&e_var(Span::EMPTY), annotation, Span::EMPTY);
            let then_body = lower_clause(self, c);
            chain = vec![TirStmt::If {
                cond,
                then_body,
                else_body: std::mem::take(&mut chain),
            }];
        }
        self.close_scope(handlers_end);
        let catch_body = chain;

        let fin: Vec<TirStmt> = finally
            .map(|f| self.lower_stmt_as_block(f))
            .unwrap_or_default();
        let (body, catch_body) = if fin.is_empty() {
            (body, catch_body)
        } else {
            (
                finally_splice::splice_finally_before_exits(body, &fin, &mut |ty| {
                    self.fresh_local(ty)
                }),
                finally_splice::splice_finally_before_exits_and_throw(
                    catch_body,
                    &fin,
                    &mut |ty| self.fresh_local(ty),
                ),
            )
        };
        let mut out = vec![TirStmt::Try {
            body,
            catch_local,
            catch_body,
        }];
        out.extend(fin);
        out
    }
}
