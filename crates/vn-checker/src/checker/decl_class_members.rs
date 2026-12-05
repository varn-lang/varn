use super::recorder::Recorder;
use super::Checker;
use vn_core::ast::ClassMember;
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;

impl<'r> Checker<'r> {
    pub(super) fn check_class_members(
        &mut self,
        rec: &mut Recorder,
        c: &vn_core::ast::ClassDecl,
        bind: &BindResult,
    ) {
        if let Some(constructor) = c.positional_constructor() {
            let saved_scope = self.cursor.current_scope;
            if let Some(ctor_scope) = self.next_child_scope(bind) {
                self.cursor.current_scope = ctor_scope;
                self.record_scope_span(
                    rec,
                    constructor.range.start.offset,
                    constructor.range.end.offset,
                    ctor_scope,
                );
            }
            self.check_param_defaults(rec, &constructor.params, bind);
            self.cursor.current_scope = saved_scope;
        }
        for member in &c.body {
            match member {
                ClassMember::Field { .. } => {}
                ClassMember::Property {
                    key,
                    type_ann,
                    init,
                    range,
                    decorators,
                    ..
                } => {
                    if !decorators.is_empty() {
                        let key_str = bind.interner.resolve(*key);
                        self.check_decorator_signatures(
                            rec,
                            decorators,
                            super::decorator_signature::DecoratorTarget::Property,
                            key_str,
                            bind,
                            false,
                            false,
                        );
                    }
                    if let Some(init_expr) = *init
                        && type_ann.is_none()
                    {
                        self.check_expr(rec, init_expr, bind);
                    }
                    if let Some(init_expr) = *init
                        && let Some(ann) = type_ann
                    {
                        let prop_ty = self.resolve_type_node_cached(ann, bind);
                        let key_str = bind.interner.resolve(*key);
                        self.with_expected(Some(prop_ty), |checker| {
                                checker.check_expr(rec, init_expr, bind);
                                let init_ty = checker.infer_type(rec, init_expr, bind);
                                if !checker.value_fits(rec, &prop_ty, &init_ty, Some(init_expr), Some(bind)) {
                                    let prop_ty_s = prop_ty.display(&checker.ty_table, &bind.interner);
                                    let init_ty_s = init_ty.display(&checker.ty_table, &bind.interner);
                                    checker.emit(
                                        Diagnostic::error(ErrorCode::TypeMismatch, format!(
                                            "type mismatch: property '{}' is declared as '{}' but initialised with '{}'",
                                            key_str, prop_ty_s, init_ty_s
                                        ))
                                        .with_range(*range),
                                    );
                                }
                            });
                    }
                }
                ClassMember::Constructor {
                    params,
                    body,
                    decorators,
                    ..
                } => {
                    let body = *body;
                    let saved_scope = self.cursor.current_scope;
                    let body_range = self.ast_arena.stmt(body).range;
                    if let Some(ctor_scope) = self.next_child_scope(bind) {
                        self.cursor.current_scope = ctor_scope;
                        self.record_scope_span(
                            rec,
                            body_range.start.offset,
                            body_range.end.offset,
                            ctor_scope,
                        );
                    }
                    let saved_caps =
                        self.cursor
                            .enclosing_caps
                            .replace(super::decorator_purity::declared_caps(
                                decorators,
                                self.ast_arena,
                                bind,
                            ));
                    self.check_param_defaults(rec, params, bind);
                    self.require_super_call(body, bind);
                    self.in_function_body(false, false, |c| c.check_stmt(rec, body, bind));
                    self.cursor.enclosing_caps = saved_caps;
                    self.cursor.current_scope = saved_scope;
                }
                ClassMember::Method {
                    params,
                    return_type,
                    body: Some(body),
                    modifiers,
                    decorators,
                    ..
                } => {
                    let body = *body;
                    let saved_scope = self.cursor.current_scope;
                    let body_range = self.ast_arena.stmt(body).range;
                    if let Some(m_scope) = self.next_child_scope(bind) {
                        self.cursor.current_scope = m_scope;
                        self.record_scope_span(
                            rec,
                            body_range.start.offset,
                            body_range.end.offset,
                            m_scope,
                        );
                    }

                    let declared_yield = return_type
                        .as_ref()
                        .filter(|_| modifiers.is_generator)
                        .map(|ann| {
                            let declared = self.resolve_type_node_cached(ann, bind);
                            vn_sem::types::yielded_by(declared, &self.ty_table)
                        });
                    let old_declared_yield =
                        std::mem::replace(&mut self.cursor.declared_yield, declared_yield);
                    let saved_expected = self.cursor.expected_return_type.take();
                    self.cursor.expected_return_type = return_type.as_ref().map(|rt| {
                        self.body_return_expectation(
                            rt,
                            modifiers.is_async,
                            modifiers.is_generator,
                            bind,
                        )
                    });
                    let saved_caps =
                        self.cursor
                            .enclosing_caps
                            .replace(super::decorator_purity::declared_caps(
                                decorators,
                                self.ast_arena,
                                bind,
                            ));
                    let saved_pure = self.cursor.pure_scope.take();
                    if super::decorator_purity::is_pure_fn(decorators, self.ast_arena, bind) {
                        self.cursor.pure_scope = Some(self.cursor.current_scope);
                    }

                    self.check_param_defaults(rec, params, bind);
                    self.in_function_body(modifiers.is_async, modifiers.is_generator, |c| {
                        c.check_stmt(rec, body, bind)
                    });
                    if return_type.is_some() && !modifiers.is_generator {
                        self.require_return(rec, body, bind);
                    }

                    self.cursor.pure_scope = saved_pure;
                    self.cursor.enclosing_caps = saved_caps;
                    self.cursor.current_scope = saved_scope;
                    self.cursor.expected_return_type = saved_expected;
                    self.cursor.declared_yield = old_declared_yield;
                }
                ClassMember::Getter {
                    return_type,
                    body: Some(body),
                    decorators,
                    ..
                } => {
                    let body = *body;
                    let saved_expected = self.cursor.expected_return_type.take();
                    self.cursor.expected_return_type = return_type
                        .as_ref()
                        .map(|rt| self.resolve_type_node_cached(rt, bind));

                    let saved_scope = self.cursor.current_scope;
                    let body_range = self.ast_arena.stmt(body).range;
                    if let Some(g_scope) = self.next_child_scope(bind) {
                        self.cursor.current_scope = g_scope;
                        self.record_scope_span(
                            rec,
                            body_range.start.offset,
                            body_range.end.offset,
                            g_scope,
                        );
                    }
                    let saved_caps =
                        self.cursor
                            .enclosing_caps
                            .replace(super::decorator_purity::declared_caps(
                                decorators,
                                self.ast_arena,
                                bind,
                            ));
                    let saved_pure = self.cursor.pure_scope.take();
                    if super::decorator_purity::is_pure_fn(decorators, self.ast_arena, bind) {
                        self.cursor.pure_scope = Some(self.cursor.current_scope);
                    }

                    self.in_function_body(false, false, |c| c.check_stmt(rec, body, bind));
                    if return_type.is_some() {
                        self.require_return(rec, body, bind);
                    }

                    self.cursor.pure_scope = saved_pure;
                    self.cursor.enclosing_caps = saved_caps;
                    self.cursor.current_scope = saved_scope;
                    self.cursor.expected_return_type = saved_expected;
                }
                ClassMember::Setter {
                    body: Some(body),
                    decorators,
                    ..
                } => {
                    let body = *body;
                    let saved_scope = self.cursor.current_scope;
                    let body_range = self.ast_arena.stmt(body).range;
                    if let Some(s_scope) = self.next_child_scope(bind) {
                        self.cursor.current_scope = s_scope;
                        self.record_scope_span(
                            rec,
                            body_range.start.offset,
                            body_range.end.offset,
                            s_scope,
                        );
                    }
                    let saved_caps =
                        self.cursor
                            .enclosing_caps
                            .replace(super::decorator_purity::declared_caps(
                                decorators,
                                self.ast_arena,
                                bind,
                            ));
                    let saved_pure = self.cursor.pure_scope.take();
                    if super::decorator_purity::is_pure_fn(decorators, self.ast_arena, bind) {
                        self.cursor.pure_scope = Some(self.cursor.current_scope);
                    }

                    self.in_function_body(false, false, |c| c.check_stmt(rec, body, bind));

                    self.cursor.pure_scope = saved_pure;
                    self.cursor.enclosing_caps = saved_caps;
                    self.cursor.current_scope = saved_scope;
                }
                ClassMember::Method { .. }
                | ClassMember::Getter { .. }
                | ClassMember::Setter { .. }
                | ClassMember::StaticBlock { .. } => {}
            }
        }
    }
}
