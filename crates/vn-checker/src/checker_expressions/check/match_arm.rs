use super::Checker;
use crate::checker::recorder::Recorder;
use vn_core::ast::ExprId;
use vn_sem::bind::BindResult;

impl<'r> Checker<'r> {
    pub(super) fn check_match(
        &mut self,
        rec: &mut Recorder,
        subject: ExprId,
        cases: &[vn_core::ast::MatchCase],
        expr: ExprId,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let arena = self.ast_arena;
        let as_statement = self.cursor.statement_position == Some(expr);
        self.check_expr(rec, subject, bind);
        let base_subject_ty = self.infer_type(rec, subject, bind);
        let mut arm_subjects = Vec::with_capacity(cases.len());
        let mut null_handled = false;
        for case in cases {
            arm_subjects.push(if null_handled {
                base_subject_ty.non_nullified(std::sync::Arc::make_mut(&mut self.ty_table))
            } else {
                base_subject_ty
            });
            let saved_scope = self.cursor.current_scope;
            if let Some(arm_scope) = self.next_child_scope(bind) {
                self.cursor.current_scope = arm_scope;
            }

            let narrowing_vec = self.match_arm_narrowings(rec, subject, case, bind);

            self.with_narrowings(&narrowing_vec, |checker| {
                let subject_ty = checker.infer_type(rec, subject, bind);
                let subject_ty = if null_handled {
                    subject_ty.non_nullified(std::sync::Arc::make_mut(&mut checker.ty_table))
                } else {
                    subject_ty
                };
                checker.check_pattern_match(rec, &case.pattern, &subject_ty, case.range, bind);
                let guard_narrowings = if let Some(g) = case.guard {
                    checker.check_expr(rec, g, bind);
                    checker.require_condition(rec, g, bind);
                    if checker.can_extract_narrowings(g) {
                        checker.extract_narrowings(rec, g, bind, true)
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                };
                checker.with_narrowings(&guard_narrowings, |checker| match &case.body {
                    vn_core::ast::MatchBody::Expr(e) if as_statement => {
                        checker.check_statement_expr(rec, *e, bind)
                    }
                    vn_core::ast::MatchBody::Expr(e) => checker.check_expr(rec, *e, bind),
                    vn_core::ast::MatchBody::Block(stmt) => checker.check_stmt(rec, *stmt, bind),
                });
            });
            self.cursor.current_scope = saved_scope;
            null_handled |= case.guard.is_none()
                && matches!(
                    &case.pattern,
                    vn_core::ast::MatchPattern::Literal(e)
                        if matches!(arena.expr(*e).kind, vn_core::ast::ExprKind::NullLiteral)
                );
        }
        rec.desugar
            .match_arm_subjects
            .insert(subject.index(), arm_subjects);
        let subject_ty = self.infer_type(rec, subject, bind);
        self.check_match_exhaustiveness(rec, expr, &subject_ty, cases, &range, bind);
        self.check_match_reachability(&subject_ty, cases, bind);
    }

    pub(crate) fn match_arm_narrowings(
        &mut self,
        rec: &mut Recorder,
        subject: ExprId,
        case: &vn_core::ast::MatchCase,
        bind: &BindResult,
    ) -> Vec<(crate::checker::places::Place, vn_sem::types::Type)> {
        let mut narrowings = Vec::new();
        if let vn_core::ast::MatchPattern::Literal(e) = &case.pattern
            && let Some(literal) = self.literal_of(*e, bind)
        {
            self.narrow_to_literal(rec, subject, literal, true, bind, &mut narrowings);
        }
        narrowings
    }
}
