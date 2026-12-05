use super::recorder::Recorder;
use super::Checker;
use std::sync::Arc;
use vn_core::ast::ClassMember;
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(super) fn check_enum(
        &mut self,
        rec: &mut Recorder,
        e: &vn_core::ast::EnumDecl,
        bind: &BindResult,
    ) {
        let declared = self.declared_type_name(bind, e.id, e.ast_id);
        let saved_class = self.cursor.current_class.replace(declared);
        let saved_scope = self.cursor.current_scope;
        if let Some(enum_scope) = self.next_child_scope(bind) {
            self.cursor.current_scope = enum_scope;
        }

        for member in &e.body {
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
                ClassMember::Method {
                    key,
                    type_params,
                    params,
                    return_type,
                    body,
                    range,
                    modifiers,
                    decorators,
                    ..
                } => {
                    if !decorators.is_empty() {
                        let key_str = bind.interner.resolve(*key);
                        self.check_decorator_signatures(
                            rec,
                            decorators,
                            super::decorator_signature::DecoratorTarget::Method,
                            key_str,
                            bind,
                            modifiers.is_async,
                            body.is_none(),
                        );
                        if let Some(body_stmt) = *body
                            && super::decorator_receiver::method_uses_receiver(
                                self.ast_arena,
                                params,
                                body_stmt,
                            )
                        {
                            self.emit(
                                    Diagnostic::error(
                                        ErrorCode::InvalidDecoratorTarget,
                                        format!("decorated method '{key_str}' cannot use 'this' or 'super': the wrapper loses the receiver"),
                                    )
                                    .with_range(*range),
                                );
                        }
                    }
                    if let Some(body_stmt) = *body {
                        let saved_method_scope = self.cursor.current_scope;
                        if let Some(m_scope) = self.next_child_scope(bind) {
                            self.cursor.current_scope = m_scope;
                            self.record_scope(rec, range.start.offset);
                        }

                        let saved_expected = self.cursor.expected_return_type.take();
                        self.cursor.expected_return_type = return_type
                            .as_ref()
                            .map(|rt| self.resolve_type_node_cached(rt, bind));

                        for tp in type_params {
                            self.generics
                                .active_type_params
                                .insert(Arc::from(bind.interner.resolve(tp.name)));
                        }

                        let saved_caps = self.cursor.enclosing_caps.replace(
                            super::decorator_purity::declared_caps(
                                decorators,
                                self.ast_arena,
                                bind,
                            ),
                        );
                        let saved_pure = self.cursor.pure_scope.take();
                        if super::decorator_purity::is_pure_fn(decorators, self.ast_arena, bind) {
                            self.cursor.pure_scope = Some(self.cursor.current_scope);
                        }

                        self.check_param_defaults(rec, params, bind);
                        self.in_function_body(modifiers.is_async, modifiers.is_generator, |c| {
                            c.check_stmt(rec, body_stmt, bind)
                        });

                        self.cursor.pure_scope = saved_pure;
                        self.cursor.enclosing_caps = saved_caps;

                        for tp in type_params {
                            self.generics
                                .active_type_params
                                .remove(bind.interner.resolve(tp.name));
                        }

                        self.cursor.expected_return_type = saved_expected;
                        self.cursor.current_scope = saved_method_scope;
                    }
                }
                ClassMember::Getter {
                    return_type,
                    body,
                    range,
                    key,
                    decorators,
                    modifiers,
                    ..
                } => {
                    if !decorators.is_empty() {
                        let key_str = bind.interner.resolve(*key);
                        self.check_decorator_signatures(
                            rec,
                            decorators,
                            super::decorator_signature::DecoratorTarget::Getter,
                            key_str,
                            bind,
                            modifiers.is_async,
                            body.is_none(),
                        );
                        if let Some(body_stmt) = *body
                            && super::decorator_receiver::method_uses_receiver(
                                self.ast_arena,
                                &[],
                                body_stmt,
                            )
                        {
                            self.emit(
                                    Diagnostic::error(
                                        ErrorCode::InvalidDecoratorTarget,
                                        format!("decorated getter '{key_str}' cannot use 'this' or 'super': the wrapper loses the receiver"),
                                    )
                                    .with_range(*range),
                                );
                        }
                    }
                    if let Some(body_stmt) = *body {
                        let saved_getter_scope = self.cursor.current_scope;
                        if let Some(g_scope) = self.next_child_scope(bind) {
                            self.cursor.current_scope = g_scope;
                            self.record_scope(rec, range.start.offset);
                        }

                        let saved_expected = self.cursor.expected_return_type.take();
                        self.cursor.expected_return_type = return_type
                            .as_ref()
                            .map(|rt| self.resolve_type_node_cached(rt, bind));

                        let saved_caps = self.cursor.enclosing_caps.replace(
                            super::decorator_purity::declared_caps(
                                decorators,
                                self.ast_arena,
                                bind,
                            ),
                        );
                        let saved_pure = self.cursor.pure_scope.take();
                        if super::decorator_purity::is_pure_fn(decorators, self.ast_arena, bind) {
                            self.cursor.pure_scope = Some(self.cursor.current_scope);
                        }

                        self.in_function_body(false, false, |c| c.check_stmt(rec, body_stmt, bind));

                        self.cursor.pure_scope = saved_pure;
                        self.cursor.enclosing_caps = saved_caps;
                        self.cursor.expected_return_type = saved_expected;
                        self.cursor.current_scope = saved_getter_scope;
                    }
                }
                ClassMember::Setter {
                    key,
                    param,
                    body,
                    range,
                    decorators,
                    modifiers,
                    ..
                } => {
                    if !decorators.is_empty() {
                        let key_str = bind.interner.resolve(*key);
                        self.check_decorator_signatures(
                            rec,
                            decorators,
                            super::decorator_signature::DecoratorTarget::Setter,
                            key_str,
                            bind,
                            modifiers.is_async,
                            body.is_none(),
                        );
                        if let Some(body_stmt) = *body
                            && super::decorator_receiver::method_uses_receiver(
                                self.ast_arena,
                                std::slice::from_ref(param),
                                body_stmt,
                            )
                        {
                            self.emit(
                                    Diagnostic::error(
                                        ErrorCode::InvalidDecoratorTarget,
                                        format!("decorated setter '{key_str}' cannot use 'this' or 'super': the wrapper loses the receiver"),
                                    )
                                    .with_range(*range),
                                );
                        }
                    }
                    if let Some(body_stmt) = *body {
                        let saved_setter_scope = self.cursor.current_scope;
                        if let Some(s_scope) = self.next_child_scope(bind) {
                            self.cursor.current_scope = s_scope;
                            self.record_scope(rec, range.start.offset);
                        }

                        let mut param_ty = param
                            .type_ann
                            .as_ref()
                            .map(|node| self.resolve_type_node_cached(node, bind))
                            .unwrap_or(Type::Dynamic);

                        if param_ty.is_unresolved()
                            && let Some(ref class_name) = self.cursor.current_class
                            && let Some(members) =
                                bind.get_class_entry(class_name).map(|e| e.members.clone())
                        {
                            let key_str = bind.interner.resolve(*key);
                            if let Some(m) = members.iter().find(|m| m.name.as_ref() == key_str) {
                                param_ty = m.ty;
                            }
                        }

                        self.check_pattern(rec, &param.pattern, &param_ty, bind);

                        let saved_caps = self.cursor.enclosing_caps.replace(
                            super::decorator_purity::declared_caps(
                                decorators,
                                self.ast_arena,
                                bind,
                            ),
                        );
                        let saved_pure = self.cursor.pure_scope.take();
                        if super::decorator_purity::is_pure_fn(decorators, self.ast_arena, bind) {
                            self.cursor.pure_scope = Some(self.cursor.current_scope);
                        }

                        self.in_function_body(false, false, |c| c.check_stmt(rec, body_stmt, bind));

                        self.cursor.pure_scope = saved_pure;
                        self.cursor.enclosing_caps = saved_caps;
                        self.cursor.current_scope = saved_setter_scope;
                    }
                }
                ClassMember::Constructor {
                    body,
                    params,
                    decorators,
                    ..
                } => {
                    if !decorators.is_empty() {
                        self.check_decorator_signatures(
                            rec,
                            decorators,
                            super::decorator_signature::DecoratorTarget::Constructor,
                            vn_core::TokenKind::Constructor.as_str(),
                            bind,
                            false,
                            false,
                        );
                        if super::decorator_receiver::method_uses_receiver(
                            self.ast_arena,
                            params,
                            *body,
                        ) {
                            self.emit(
                                Diagnostic::error(
                                    ErrorCode::InvalidDecoratorTarget,
                                    "decorated constructor cannot use 'this' or 'super': the wrapper loses the receiver".to_owned(),
                                )
                                .with_range(self.ast_arena.stmt(*body).range),
                            );
                        }
                    }
                    let body = *body;
                    let saved_scope = self.cursor.current_scope;
                    if let Some(ctor_scope) = self.next_child_scope(bind) {
                        self.cursor.current_scope = ctor_scope;
                        self.record_scope(rec, self.ast_arena.stmt(body).range.start.offset);
                    }
                    let saved_caps =
                        self.cursor
                            .enclosing_caps
                            .replace(super::decorator_purity::declared_caps(
                                decorators,
                                self.ast_arena,
                                bind,
                            ));
                    self.in_function_body(false, false, |c| c.check_stmt(rec, body, bind));
                    self.cursor.enclosing_caps = saved_caps;
                    self.cursor.current_scope = saved_scope;
                }
                ClassMember::StaticBlock { body, range } => {
                    let body = *body;
                    let saved_block_scope = self.cursor.current_scope;
                    if let Some(m_scope) = self.next_child_scope(bind) {
                        self.cursor.current_scope = m_scope;
                        self.record_scope(rec, range.start.offset);
                    }
                    self.check_stmt(rec, body, bind);
                    self.cursor.current_scope = saved_block_scope;
                }
            }
        }

        self.cursor.current_scope = saved_scope;
        self.cursor.current_class = saved_class;
    }
}
