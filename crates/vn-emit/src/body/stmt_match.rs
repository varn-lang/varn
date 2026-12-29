use super::context::FnEmitter;
use super::match_pattern::MatchDest;
use crate::ty::lower_type;
use vn_core::ast::{ExprId, MatchBody, MatchCase};
use vn_tir::{BackendTy, Resolution, TirExpr, TirExprKind, TirStmt};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_match(
        &mut self,
        subject: ExprId,
        cases: &[MatchCase],
        dest: MatchDest,
    ) -> Vec<TirStmt> {
        let subj = self.lower_expr(subject);
        let mut out = std::mem::take(&mut self.pending);
        let s = self.hoist(subj);
        out.extend(std::mem::take(&mut self.pending));
        let chain = self.match_cases(&s, subject, cases, 0, dest);
        out.extend(chain);
        out
    }

    pub(super) fn lower_match_stmt(
        &mut self,
        subject: ExprId,
        cases: &[MatchCase],
    ) -> Vec<TirStmt> {
        self.lower_match(subject, cases, MatchDest::Statement)
    }

    pub(super) fn lower_match_expr(
        &mut self,
        subject: ExprId,
        cases: &[MatchCase],
        ty: BackendTy,
        span: vn_tir::Span,
    ) -> TirExpr {
        let result = self.fresh_local(ty);
        self.pending.push(TirStmt::Let {
            local: result,
            ty,
            init: None,
        });
        let chain = self.lower_match(subject, cases, MatchDest::Assign(result));
        self.pending.extend(chain);
        TirExpr {
            kind: TirExprKind::Var,
            ty,
            res: Resolution::Local(result),
            span,
        }
    }

    fn deliver_arm(
        &mut self,
        body: &mut Vec<TirStmt>,
        value: TirExpr,
        dest: MatchDest,
        span: vn_tir::Span,
    ) {
        match dest {
            MatchDest::Statement => body.push(TirStmt::Expr(value)),
            MatchDest::Return => body.push(TirStmt::Return(Some(value))),
            MatchDest::Assign(local) => body.push(TirStmt::Expr(TirExpr {
                kind: TirExprKind::Assign {
                    target: Box::new(TirExpr {
                        kind: TirExprKind::Var,
                        ty: value.ty,
                        res: Resolution::Local(local),
                        span,
                    }),
                    value: Box::new(value),
                },
                ty: BackendTy::Void,
                res: Resolution::None,
                span,
            })),
        }
    }

    pub(super) fn match_cases(
        &mut self,
        s: &TirExpr,
        subject: ExprId,
        cases: &[MatchCase],
        i: usize,
        dest: MatchDest,
    ) -> Vec<TirStmt> {
        let Some(case) = cases.get(i) else {
            return match dest {
                MatchDest::Statement => vec![],
                MatchDest::Return | MatchDest::Assign(_) => vec![TirStmt::NoMatch(s.span)],
            };
        };

        self.open_scope();
        let arm_subject = self.arm_subject(s, subject, i);
        let (cond, bindings) = self.match_pattern(&arm_subject, &case.pattern);

        let guard = case.guard.map(|g| {
            let gexpr = self.lower_expr(g);
            let pending = std::mem::take(&mut self.pending);
            (pending, gexpr)
        });
        let mut then_body: Vec<TirStmt> = Vec::new();

        let value = match &case.body {
            MatchBody::Expr(e) => Some(self.lower_expr(*e)),
            MatchBody::Block(stmt) => {
                then_body.extend(self.lower_stmt_as_block(*stmt));
                vn_core::ast::can_complete_normally(*stmt, self.ast_arena).then_some(TirExpr {
                    kind: TirExprKind::NullLit,
                    ty: crate::ty::NULL_TY,
                    res: Resolution::None,
                    span: s.span,
                })
            }
        };
        then_body.extend(std::mem::take(&mut self.pending));
        if let Some(value) = value {
            self.deliver_arm(&mut then_body, value, dest, s.span);
        }
        self.close_scope(s.span.end);

        let yields = match dest {
            MatchDest::Return | MatchDest::Assign(_) => true,
            MatchDest::Statement => false,
        };
        let last_arm = yields && i + 1 == cases.len();
        let always = last_arm || matches!(cond.kind, TirExprKind::BoolLit(true));
        if guard.is_none() && always {
            let mut taken = bindings;
            taken.extend(then_body);
            return taken;
        }

        let else_body = self.match_cases(s, subject, cases, i + 1, dest);
        match guard {
            None => {
                let mut m = bindings;
                m.extend(then_body);
                vec![TirStmt::If {
                    cond,
                    then_body: m,
                    else_body,
                }]
            }
            Some((gpending, gexpr)) => {
                let mut matched = bindings;
                matched.extend(gpending);
                matched.push(TirStmt::If {
                    cond: gexpr,
                    then_body,
                    else_body: else_body.clone(),
                });
                vec![TirStmt::If {
                    cond,
                    then_body: matched,
                    else_body,
                }]
            }
        }
    }

    fn arm_subject(&mut self, s: &TirExpr, subject: ExprId, arm: usize) -> TirExpr {
        let Some(checked) = self
            .m
            .desugar
            .match_arm_subjects
            .get(&subject.index())
            .and_then(|arms| arms.get(arm))
        else {
            return s.clone();
        };
        let ty = lower_type(
            checked,
            self.m.checker_table,
            self.m.interner,
            self.tt,
            self.m.names,
        );
        self.cast_to(s.clone(), ty)
    }
}
