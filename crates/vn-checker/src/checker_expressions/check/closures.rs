use super::Checker;
use crate::checker::recorder::Recorder;
use std::sync::Arc;
use vn_core::ast::{ArrowBody, ExprId};
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;
mod casts;

impl<'r> Checker<'r> {
    pub(super) fn check_arrow(
        &mut self,
        rec: &mut Recorder,
        type_params: &[vn_core::ast::TypeParam],
        params: &[vn_core::ast::Param],
        return_type: &Option<vn_core::ast::TypeNode>,
        body: &ArrowBody,
        is_async: bool,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let declared_tps = self.enter_type_params(type_params, bind);
        let params = params.to_vec();
        let return_type = return_type.clone();
        let body = body.clone();
        let saved_expected = self.cursor.expected_return_type.take();

        self.cursor.expected_return_type = match return_type.as_ref() {
            Some(rt) => Some(self.body_return_expectation(rt, is_async, false, bind)),
            None => self.expected_return_from_fn_type().map(|t| {
                if is_async {
                    vn_sem::types::awaited(&t, &self.ty_table)
                } else {
                    t
                }
            }),
        };

        let saved_scope = self.cursor.current_scope;
        if let Some(fn_scope) = self.next_child_scope(bind) {
            self.cursor.current_scope = fn_scope;
            self.record_scope_span(rec, range.start.offset, range.end.offset, fn_scope);
        }

        let mut injected_type_params: Vec<Arc<str>> = vec![];
        if let Some(expected_fn) = self.expected_fn_type() {
            for ep in &expected_fn.params {
                if let vn_core::TypeKind::Named(n, origin) = self.ty_table.get(ep.ty)
                    && !vn_core::is_lang_type(n, origin)
                {
                    let n_str = bind.interner.resolve(n);
                    injected_type_params.push(Arc::from(n_str));
                }
            }
            if let vn_core::TypeKind::Named(n, origin) = self.ty_table.get(expected_fn.return_type)
                && !vn_core::is_lang_type(n, origin)
            {
                let n_str = bind.interner.resolve(n);
                injected_type_params.push(Arc::from(n_str));
            }
            for tp in &injected_type_params {
                self.generics.active_type_params.insert(tp.clone());
            }
            self.apply_contextual_arrow_params(rec, &params, &expected_fn, bind);
        }

        self.check_param_defaults(rec, &params, bind);
        let block = match &body {
            ArrowBody::Block(stmt) if return_type.is_some() => Some(*stmt),
            ArrowBody::Block(_) | ArrowBody::Expr(_) => None,
        };
        let annotated = return_type.is_some();
        self.in_function_body(bind, is_async, false, |c| {
            c.check_arrow_body(rec, body, annotated, range, bind)
        });
        if let Some(block) = block {
            self.require_return(rec, block, bind);
        }

        self.cursor.current_scope = saved_scope;
        self.cursor.expected_return_type = saved_expected;
        for tp in injected_type_params.iter().chain(&declared_tps) {
            self.generics.active_type_params.remove(tp.as_ref());
        }
        self.mark_infer_env_dirty();
    }

    pub(super) fn check_function_expr(
        &mut self,
        rec: &mut Recorder,
        type_params: &[vn_core::ast::TypeParam],
        params: &[vn_core::ast::Param],
        return_type: &Option<vn_core::ast::TypeNode>,
        body: vn_core::ast::StmtId,
        is_async: bool,
        is_generator: bool,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let declared_tps = self.enter_type_params(type_params, bind);
        let return_type = return_type.clone();
        let saved_expected = self.cursor.expected_return_type.take();
        self.cursor.expected_return_type = return_type
            .as_ref()
            .map(|rt| self.body_return_expectation(rt, is_async, is_generator, bind));

        let saved_scope = self.cursor.current_scope;
        if let Some(fn_scope) = self.next_child_scope(bind) {
            self.cursor.current_scope = fn_scope;
            self.record_scope_span(rec, range.start.offset, range.end.offset, fn_scope);
        }

        self.check_param_defaults(rec, params, bind);
        let outer_super = std::mem::replace(&mut self.cursor.super_reachable, false);
        self.in_function_body(bind, is_async, is_generator, |c| {
            c.check_stmt(rec, body, bind)
        });
        self.cursor.super_reachable = outer_super;
        if return_type.is_some() && !is_generator {
            self.require_return(rec, body, bind);
        }

        self.cursor.current_scope = saved_scope;
        self.cursor.expected_return_type = saved_expected;
        for tp in &declared_tps {
            self.generics.active_type_params.remove(tp.as_ref());
        }
    }

    fn enter_type_params(
        &mut self,
        type_params: &[vn_core::ast::TypeParam],
        bind: &BindResult,
    ) -> Vec<Arc<str>> {
        let mut entered = Vec::new();
        for tp in type_params {
            let name: Arc<str> = Arc::from(bind.interner.resolve(tp.name));
            if self.generics.active_type_params.insert(name.clone()) {
                entered.push(name);
            }
        }
        entered
    }

    fn is_enum_type_of(&self, t: &Type, bind: &BindResult) -> bool {
        let vn_core::TypeKind::Named(n, origin) = self.ty_table.get(t.0) else {
            return false;
        };
        let name = self.resolve_bind_atom(bind, n);
        let origin_modules: Vec<String> = origin
            .map(|o| self.resolve_bind_atom(bind, o).to_string())
            .into_iter()
            .collect();
        crate::checker_expressions::members::is_enum_type(
            self.resolver,
            bind,
            &name,
            &origin_modules,
        )
    }

    pub(super) fn check_await(
        &mut self,
        rec: &mut Recorder,
        argument: ExprId,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        if self.cursor.pure_scope.is_some() {
            self.forbid_pure("suspend on 'await' (pure functions are synchronous)", range);
        }
        if !self.cursor.in_async {
            self.emit(
                Diagnostic::error(
                    ErrorCode::AwaitOutsideAsync,
                    "'await' is only valid inside an async function or at the top level",
                )
                .with_range(range),
            );
        }
        self.check_expr(rec, argument, bind);
        let arg_ty = self.infer_type(rec, argument, bind);
        if !self.reject_unknown_operand(&arg_ty, "await", range)
            && !arg_ty.is_error()
            && !vn_sem::types::is_awaitable(&arg_ty, &self.ty_table)
        {
            let arg_ty_s = arg_ty.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::AwaitHasNoEffect,
                    format!(
                        "'await' needs a Task, but the value is '{arg_ty_s}': remove the `await`"
                    ),
                )
                .with_range(range),
            );
        }
        self.forget_all_members();
    }

    pub(super) fn check_yield(
        &mut self,
        rec: &mut Recorder,
        argument: Option<ExprId>,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        if self.cursor.pure_scope.is_some() {
            self.forbid_pure("suspend on 'yield' (pure functions are synchronous)", range);
        }
        if !self.cursor.in_generator {
            self.emit(
                Diagnostic::error(
                    ErrorCode::YieldOutsideGenerator,
                    "`yield` is only valid inside a generator: declare the function as `function*`",
                )
                .with_range(range),
            );
        }
        let declared = self.cursor.declared_yield;
        let ty = if let Some(arg) = argument {
            self.with_expected(declared, |c| c.check_expr(rec, arg, bind));
            let given = self.infer_type(rec, arg, bind);
            let yields_null =
                given == Type::Null || (!given.is_error() && given.is_nullable(&self.ty_table));
            if let Some(declared) = declared
                && !yields_null
                && !self.value_fits(rec, &declared, &given, Some(arg), Some(bind))
            {
                let declared_s = declared.display(&self.ty_table, &bind.interner);
                let given_s = given.display(&self.ty_table, &bind.interner);
                self.emit(
                        vn_core::Diagnostic::error(
                            vn_core::ErrorCode::TypeMismatch,
                            format!(
                                "type mismatch: the generator yields '{declared_s}', but this yields '{given_s}'"
                            ),
                        )
                        .with_range(self.ast_arena.expr(arg).range),
                    );
            }
            if yields_null {
                let given_s = given.display(&self.ty_table, &bind.interner);
                self.emit(
                    vn_core::Diagnostic::error(
                        vn_core::ErrorCode::TypeMismatch,
                        format!(
                            "a generator cannot yield '{given_s}': null marks the end of the iteration"
                        ),
                    )
                    .with_range(self.ast_arena.expr(arg).range),
                );
            }
            given
        } else {
            self.emit(
                vn_core::Diagnostic::error(
                    vn_core::ErrorCode::TypeMismatch,
                    "a yield needs the value it produces: null marks the end of the iteration"
                        .to_string(),
                )
                .with_range(range),
            );
            Type::Void
        };
        if let Some(yields) = &mut self.cursor.yielded_types {
            yields.push(ty);
        }
        self.forget_all_members();
    }

    fn check_arrow_body(
        &mut self,
        rec: &mut Recorder,
        body: ArrowBody,
        annotated: bool,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        match body {
            ArrowBody::Block(stmt) => self.check_stmt(rec, stmt, bind),
            ArrowBody::Expr(e) => {
                let expected_ret = self.cursor.expected_return_type;
                self.with_expected(expected_ret, |c| c.check_expr(rec, e, bind));
                self.check_predicate_return(rec, e, bind);
                let actual = self.infer_type(rec, e, bind);
                if let Some(expected) = self.cursor.expected_return_type {
                    let expected_kind = self.ty_table.get(expected.0);
                    let is_tp = !annotated
                        && matches!(expected_kind, vn_core::TypeKind::Named(n, _) if self.generics.active_type_params.contains(bind.interner.resolve(n)));
                    let expected = if self.predicate_subject(bind).is_some() {
                        Type::Bool
                    } else {
                        expected
                    };
                    let expected_kind = self.ty_table.get(expected.0);
                    let is_void = matches!(
                        expected_kind,
                        vn_core::TypeKind::Primitive(vn_core::LangPrimitive::Void)
                    );
                    if !is_tp
                        && !is_void
                        && !self.types_compatible_cached(&expected, &actual, Some(bind))
                    {
                        let expected_s = expected.display(&self.ty_table, &bind.interner);
                        let actual_s = actual.display(&self.ty_table, &bind.interner);
                        self.emit(
                            Diagnostic::error(ErrorCode::TypeMismatch, format!(
                                "type mismatch: arrow function is declared to return '{expected_s}', but returns '{actual_s}'"
                            ))
                            .with_range(range),
                        );
                    }
                }
            }
        }
    }
}
