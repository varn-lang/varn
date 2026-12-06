use super::super::Checker;
use crate::checker::places::Place;
use crate::checker::recorder::Recorder;
use vn_core::ast::{StmtId, StmtKind};
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn check_stmts(&mut self, rec: &mut Recorder, stmts: &[StmtId], bind: &BindResult) {
        self.check_stmts_with_guards(rec, stmts, None, bind);
    }

    pub(crate) fn check_asserting_body(
        &mut self,
        rec: &mut Recorder,
        stmts: &[StmtId],
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        self.check_stmts_with_guards(rec, stmts, Some(range), bind);
    }

    fn check_stmts_with_guards(
        &mut self,
        rec: &mut Recorder,
        stmts: &[StmtId],
        exit: Option<vn_core::SourceRange>,
        bind: &BindResult,
    ) {
        let arena = self.ast_arena;
        let mut i = 0;
        while i < stmts.len() && !self.interrupt.is_requested() {
            let stmt_id = stmts[i];
            let stmt = arena.stmt(stmt_id);

            if matches!(&stmt.kind, StmtKind::Throw { .. } | StmtKind::Return { .. }) {
                self.check_stmt(rec, stmt_id, bind);

                for &later_id in &stmts[i + 1..] {
                    let later = arena.stmt(later_id);
                    self.emit(
                        Diagnostic::warning(ErrorCode::UnreachableCode, "unreachable code")
                            .with_range(later.range),
                    );
                    self.check_stmt(rec, later_id, bind);
                }
                return;
            }

            if let Some(guard_narrowings) = self.extract_guard_narrowings(rec, stmt_id, bind) {
                self.check_stmt(rec, stmt_id, bind);

                self.push_narrowings(&guard_narrowings);
                self.check_stmts_with_guards(rec, &stmts[i + 1..], exit, bind);
                self.pop_narrowings(&guard_narrowings);
                return;
            }

            self.check_stmt(rec, stmt_id, bind);
            let mut filled = self.narrowing_after_assignment(rec, stmt_id, bind);
            filled.extend(self.narrowing_after_assertion(rec, stmt_id, bind));
            if !filled.is_empty() {
                self.push_narrowings(&filled);
                self.check_stmts_with_guards(rec, &stmts[i + 1..], exit, bind);
                self.pop_narrowings(&filled);
                return;
            }
            i += 1;
        }
        if let Some(range) = exit
            && !self.interrupt.is_requested()
        {
            self.check_assertion_exit(rec, range, bind);
        }
    }

    fn extract_guard_narrowings(
        &mut self,
        rec: &mut Recorder,
        stmt: StmtId,
        bind: &BindResult,
    ) -> Option<Vec<(Place, Type)>> {
        let (test, consequent, alternate) = match &self.ast_arena.stmt(stmt).kind {
            StmtKind::If {
                test,
                consequent,
                alternate,
            } => (*test, *consequent, *alternate),
            StmtKind::Block { .. }
            | StmtKind::Empty
            | StmtKind::Expr { .. }
            | StmtKind::Decl(_)
            | StmtKind::Error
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
            | StmtKind::Debugger => return None,
        };
        if alternate.is_some() {
            return None;
        }
        if super::super::completion::can_complete_normally(consequent, self.ast_arena) {
            return None;
        }
        if !self.can_extract_narrowings(test) {
            return None;
        }
        let narrowings = self.extract_narrowings(rec, test, bind, false);
        if narrowings.is_empty() {
            None
        } else {
            Some(narrowings)
        }
    }

    pub(crate) fn with_narrowings(
        &mut self,
        narrowings: &[(Place, Type)],
        f: impl FnOnce(&mut Self),
    ) {
        if narrowings.is_empty() {
            f(self);
            return;
        }

        self.push_narrowings(narrowings);
        f(self);
        self.pop_narrowings(narrowings);
    }

    pub(crate) fn in_branch<R>(
        &mut self,
        rec: &mut Recorder,
        test: vn_core::ast::ExprId,
        bind: &BindResult,
        taken: bool,
        f: impl FnOnce(&mut Self, &mut Recorder) -> R,
    ) -> R {
        if !self.can_extract_narrowings(test) {
            return f(self, rec);
        }
        let narrowings = self.extract_narrowings(rec, test, bind, taken);
        if narrowings.is_empty() {
            return f(self, rec);
        }
        self.push_narrowings(&narrowings);
        let out = f(self, rec);
        self.pop_narrowings(&narrowings);
        out
    }

    fn push_narrowings(&mut self, narrowings: &[(Place, Type)]) {
        for (place, ty) in narrowings {
            self.narrow
                .narrowed
                .entry(place.clone())
                .or_default()
                .push(*ty);
        }
        self.mark_infer_env_dirty();
    }

    fn pop_narrowings(&mut self, narrowings: &[(Place, Type)]) {
        for (place, _) in narrowings {
            if let Some(stack) = self.narrow.narrowed.get_mut(place) {
                stack.pop();
            }
        }
        self.mark_infer_env_dirty();
    }
}
