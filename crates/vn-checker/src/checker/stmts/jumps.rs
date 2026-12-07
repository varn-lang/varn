use super::super::Checker;
use crate::checker::recorder::Recorder;
use vn_core::ast::ExprId;
use vn_core::{Diagnostic, ErrorCode, SourceRange, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(super) fn check_return_stmt(
        &mut self,
        rec: &mut Recorder,
        argument: Option<ExprId>,
        range: SourceRange,
        bind: &BindResult,
    ) {
        if !self.cursor.in_function {
            self.emit(
                Diagnostic::error(
                    ErrorCode::ReturnOutsideFunction,
                    "a 'return' statement can only be used within a function body",
                )
                .with_range(range),
            );
        }

        let actual = if let Some(arg) = argument {
            let expected_ret = self.cursor.expected_return_type;
            if expected_ret.is_some_and(|ty| self.can_defer_decoder_return(ty, bind)) {
                let mut tail = arg;
                while let vn_core::ast::ExprKind::Paren { expression } =
                    &self.ast_arena.expr(tail).kind
                {
                    tail = *expression;
                }
                rec.decoder_returns.insert(tail.index());
            }
            self.with_expected(expected_ret, |c| {
                c.check_expr(rec, arg, bind);
                c.infer_type(rec, arg, bind)
            })
        } else {
            Type::Void
        };

        if self.cursor.in_generator {
            if argument.is_some() {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::GeneratorReturnsValue,
                        "a generator cannot return a value: use `yield`, or a bare `return` to stop",
                    )
                    .with_range(range),
                );
            }
            return;
        }

        if let Some(value) = argument {
            self.check_predicate_return(rec, value, bind);
        } else {
            self.check_assertion_exit(rec, range, bind);
        }

        if let Some(expected) = self.cursor.expected_return_type {
            let expected_kind = self.ty_table.get(expected.0);
            let check_expected = if let TypeKind::TypePredicate { asserts, .. } = expected_kind {
                if asserts {
                    Type::Void
                } else {
                    Type::Bool
                }
            } else {
                expected
            };
            let deferred = argument.is_some()
                && actual.is_unresolved()
                && self.can_defer_decoder_return(check_expected, bind);
            let fits = if check_expected == Type::This {
                argument.is_some_and(|value| self.is_receiver_value(rec, value, bind))
            } else {
                deferred || self.value_fits(rec, &check_expected, &actual, argument, Some(bind))
            };
            if !fits {
                let expected_s = expected.display(&self.ty_table, &bind.interner);
                let actual_s = actual.display(&self.ty_table, &bind.interner);
                self.emit(
                    Diagnostic::error(ErrorCode::TypeMismatch, format!(
                        "type mismatch: function is declared to return '{expected_s}', but returns '{actual_s}'"
                    ))
                    .with_range(range),
                );
            }
        }
    }

    pub(super) fn check_break_stmt(&mut self, range: SourceRange) {
        if self.cursor.loop_depth == 0 && self.cursor.switch_depth == 0 {
            self.emit(
                Diagnostic::error(
                    ErrorCode::InvalidBreakTarget,
                    "a 'break' statement can only be used within an enclosing iteration or switch statement",
                )
                .with_range(range),
            );
        }
    }

    pub(super) fn check_jump_label(
        &mut self,
        label: Option<vn_core::Atom>,
        code: ErrorCode,
        range: SourceRange,
        bind: &BindResult,
    ) {
        let Some(label) = label else {
            return;
        };
        if self.cursor.loop_labels.contains(&label) {
            return;
        }
        self.emit(
            Diagnostic::error(
                code,
                format!(
                    "no enclosing loop is labelled '{}'",
                    bind.interner.resolve(label)
                ),
            )
            .with_range(range),
        );
    }

    pub(super) fn check_continue_stmt(&mut self, range: SourceRange) {
        if self.cursor.loop_depth == 0 {
            self.emit(
                Diagnostic::error(
                    ErrorCode::InvalidContinueTarget,
                    "a 'continue' statement can only be used within an enclosing iteration statement",
                )
                .with_range(range),
            );
        }
    }
}
