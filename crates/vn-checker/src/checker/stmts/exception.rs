use super::super::Checker;
use crate::checker::recorder::Recorder;
use vn_core::ast::{CatchClause, ExprId, StmtId};
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(super) fn check_try_stmt(
        &mut self,
        rec: &mut Recorder,
        block: StmtId,
        catches: Vec<CatchClause>,
        finally: Option<StmtId>,
        bind: &BindResult,
    ) {
        self.check_stmt(rec, block, bind);
        self.check_catch_order(&catches, bind);
        for clause in &catches {
            self.with_next_child_scope(
                rec,
                bind,
                self.ast_arena.stmt(clause.body).range.start.offset,
                |checker, rec| {
                    if let Some(param) = &clause.param {
                        let catch_ty = if let Some(ann) = &clause.type_ann {
                            let declared = checker.resolve_type_node_cached(ann, bind);
                            if !declared.is_error() && !checker.is_throwable(&declared, bind) {
                                let shown = declared.display(&checker.ty_table, &bind.interner);
                                checker.emit(
                                    Diagnostic::error(
                                        ErrorCode::InvalidThrowOperand,
                                        format!(
                                            "cannot catch a value of type `{shown}`: caught values must be `Error` or a subclass"
                                        ),
                                    )
                                    .with_range(ann.range),
                                );
                            }
                            if let Some(instance) =
                                checker.unproven_instance(Type::Dynamic, declared, bind)
                            {
                                let shown = instance.display(&checker.ty_table, &bind.interner);
                                checker.emit(
                                    Diagnostic::error(
                                        ErrorCode::IsNeedsRuntimeType,
                                        format!(
                                            "cannot catch '{shown}': type arguments are erased at run time; catch it with `dynamic` arguments"
                                        ),
                                    )
                                    .with_range(ann.range),
                                );
                            }
                            declared
                        } else {
                            Type::core_error(
                                vn_core::RuntimeErrorKind::Error,
                                &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
                            )
                        };
                        checker.check_pattern(rec, param, &catch_ty, bind);
                    }
                    checker.check_stmt(rec, clause.body, bind);
                },
            );
        }
        if let Some(fin) = finally {
            self.reject_return_in_finally(fin);
            self.check_stmt(rec, fin, bind);
        }
    }

    fn check_catch_order(&mut self, catches: &[CatchClause], bind: &BindResult) {
        let mut caught: Vec<Type> = Vec::new();
        let mut everything = false;
        for clause in catches {
            if everything {
                self.unreachable_catch(
                    clause,
                    "the clause without a type above already catches every error; write it last",
                );
                continue;
            }
            let Some(annotation) = &clause.type_ann else {
                everything = true;
                continue;
            };
            let declared = self.resolve_type_node_cached(annotation, bind);
            if declared.is_error() || !self.is_throwable(&declared, bind) {
                continue;
            }
            let named = if let vn_core::TypeKind::Union(list) = self.ty_table.get(declared.0) {
                self.ty_table
                    .get_list(list)
                    .iter()
                    .map(|id| Type::resolved(*id))
                    .collect()
            } else {
                vec![declared]
            };
            let covered = named.iter().all(|member| {
                caught
                    .iter()
                    .any(|earlier| self.types_compatible_cached(earlier, member, Some(bind)))
            });
            if covered {
                let shown = declared.display(&self.ty_table, &bind.interner);
                self.unreachable_catch(
                    clause,
                    &format!("every `{shown}` is already caught by a clause above"),
                );
            }
            caught.extend(named);
        }
    }

    fn unreachable_catch(&mut self, clause: &CatchClause, why: &str) {
        self.emit(
            Diagnostic::error(
                ErrorCode::UnreachableCatchClause,
                format!("unreachable catch clause: {why}"),
            )
            .with_range(clause.range),
        );
    }

    pub(super) fn check_throw_stmt(
        &mut self,
        rec: &mut Recorder,
        argument: ExprId,
        bind: &BindResult,
    ) {
        if self.cursor.pure_scope.is_some() {
            self.forbid_pure(
                "throw (pure functions cannot raise)",
                self.ast_arena.expr(argument).range,
            );
        }
        self.check_expr(rec, argument, bind);
        let thrown = self.infer_type(rec, argument, bind);
        if self.reject_dynamic_operand(&thrown, "throw", self.ast_arena.expr(argument).range) {
            return;
        }
        if !self.is_throwable(&thrown, bind) {
            let thrown_s = thrown.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::InvalidThrowOperand,
                    format!(
                        "cannot throw a value of type `{thrown_s}`: thrown values must be `Error` or a subclass"
                    ),
                )
                .with_range(self.ast_arena.expr(argument).range),
            );
        }
    }
}
