use super::recorder::Recorder;
use super::Checker;
use std::sync::Arc;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(super) fn check_function_decl(
        &mut self,
        rec: &mut Recorder,
        f: &vn_core::ast::FunctionDecl,
        bind: &BindResult,
    ) {
        let exported = std::mem::take(&mut self.cursor.exporting);
        let at_module_level =
            bind.scopes.get(self.cursor.current_scope).kind == vn_sem::scope::ScopeKind::Global;
        self.check_signature_type_names(&f.type_params, &f.params, f.return_type.as_ref(), bind);
        let saved_expected = self.cursor.expected_return_type.take();
        let saved_scope = self.cursor.current_scope;
        let next_scope = self.next_child_scope(bind);
        if let Some(fn_scope) = next_scope {
            self.cursor.current_scope = fn_scope;
            self.record_scope_span(rec, f.range.start.offset, f.range.end.offset, fn_scope);
        }
        let mut injected_tps = Vec::new();
        let forwards_type_args =
            vn_core::ast::decorators::takes_type_args(f.into(), self.ast_arena, &bind.interner);
        let unforwarded_before = self.generics.unforwarded_type_params.len();
        for tp in &f.type_params {
            let tp_name: Arc<str> = Arc::from(bind.interner.resolve(tp.name));
            self.generics.active_type_params.insert(tp_name.clone());
            if !forwards_type_args && !f.modifiers.is_declare {
                self.generics.unforwarded_type_params.push(tp_name.clone());
            }
            injected_tps.push(tp_name);
        }
        self.cursor.expected_return_type = f.return_type.as_ref().map(|rt| {
            self.body_return_expectation(rt, f.modifiers.is_async, f.modifiers.is_generator, bind)
        });

        let is_gen = f.modifiers.is_generator;
        let declared_yield = f.return_type.as_ref().filter(|_| is_gen).map(|ann| {
            let declared = self.resolve_type_node_cached(ann, bind);
            vn_sem::types::yielded_by(declared, &self.ty_table)
        });
        let old_declared_yield = std::mem::replace(&mut self.cursor.declared_yield, declared_yield);
        let old_yields = if is_gen {
            self.cursor.yielded_types.replace(Vec::new())
        } else {
            None
        };

        let saved_pure = self.cursor.pure_scope.take();
        if super::decorator_purity::is_pure_fn(&f.decorators, self.ast_arena, bind) {
            self.cursor.pure_scope = next_scope.or(Some(self.cursor.current_scope));
        }

        self.check_param_defaults(rec, &f.params, bind);
        if !f.modifiers.is_declare && !f.modifiers.is_native {
            let effects = self.closure_assigned_symbols(
                super::stmts::closure_effects::ClosureBodyRef::Stmt(f.body),
                bind,
            );
            if let Some(id) = bind
                .scopes
                .get(self.cursor.current_scope)
                .resolve(f.id, &bind.scopes)
            {
                let entry = self.narrow.closure_effects.entry(id).or_default();
                entry.vars.extend(effects.vars.iter().copied());
                entry.vars.sort();
                entry.vars.dedup();
            }
        }
        self.in_function_body(bind, f.modifiers.is_async, f.modifiers.is_generator, |c| {
            c.check_stmt(rec, f.body, bind)
        });
        let has_body = !f.modifiers.is_declare && !f.modifiers.is_native;
        if f.return_type.is_some() && !is_gen && has_body {
            self.require_return(rec, f.body, bind);
        }

        self.cursor.pure_scope = saved_pure;

        let inferred = if is_gen {
            let yields = self.cursor.yielded_types.take().unwrap_or_default();
            self.cursor.yielded_types = old_yields;
            f.return_type.is_none().then(|| {
                let yielded = if yields.is_empty() {
                    Type::Void
                } else {
                    Type::union(yields, Arc::make_mut(&mut self.ty_table))
                };
                vn_sem::types::generator_of(
                    yielded,
                    f.modifiers.is_async,
                    Arc::make_mut(&mut self.ty_table),
                )
            })
        } else if f.return_type.is_none() && has_body {
            let returned = crate::checker_expressions::infer::arrow_body_return_type(
                vn_core::ast::ArrowBody::Block(f.body),
                self,
                rec,
                bind,
            );
            Some(vn_sem::types::async_fn_return(
                returned,
                f.modifiers.is_async,
                Arc::make_mut(&mut self.ty_table),
            ))
        } else {
            None
        };
        if let Some(returned) = inferred {
            let scope = bind.scopes.get(saved_scope);
            if let Some(sym_id) = scope.resolve(f.id, &bind.scopes)
                && let Some(fn_ty) = rec
                    .symbol_types
                    .get(&sym_id)
                    .copied()
                    .or_else(|| bind.arena.get(sym_id).ty)
                && let vn_core::TypeKind::Fn(fid) = self.ty_table.get(fn_ty.0)
            {
                let mut ft = self.ty_table.get_function(fid).clone();
                ft.return_type = returned.0;
                let new_fn_ty = Type::fn_(ft, Arc::make_mut(&mut self.ty_table));
                self.record_type_with_symbol(rec, f.id_offset, new_fn_ty, sym_id);
            }
        }

        self.cursor.declared_yield = old_declared_yield;
        self.cursor.current_scope = saved_scope;
        self.cursor.expected_return_type = saved_expected;
        for tp in &injected_tps {
            self.generics.active_type_params.remove(tp.as_ref());
        }
        self.generics
            .unforwarded_type_params
            .truncate(unforwarded_before);
        if !f.decorators.is_empty() {
            let name = bind.interner.resolve(f.id);
            self.cursor.declaring_host = f.modifiers.is_declare;
            self.check_decorator_signatures(
                rec,
                &f.decorators,
                super::decorator_signature::DecoratorTarget::Function,
                name,
                bind,
                f.modifiers.is_async,
                false,
            );
            self.cursor.declaring_host = false;
            let has_test = vn_core::ast::decorators::match_builtin(
                self.ast_arena,
                &bind.interner,
                &f.decorators,
            )
            .into_iter()
            .any(|m| {
                matches!(
                    m.result,
                    Some(Ok(vn_core::ast::decorators::BuiltinDecorator::Test))
                )
            });
            if has_test
                && f.params
                    .iter()
                    .any(|p| p.default.is_none() && !p.is_optional && !p.is_rest)
            {
                self.emit(
                    vn_core::diagnostics::Diagnostic::error(
                        vn_core::diagnostics::ErrorCode::InvalidDecoratorTarget,
                        format!(
                            "`@test` function '{name}' must take no required arguments (the runner calls it with none)"
                        ),
                    )
                    .with_range(f.range),
                );
            }
            if self.has_builtin(
                &f.decorators,
                bind,
                vn_core::ast::decorator_kind::BuiltinDecoratorKind::Inline,
            ) {
                self.check_inline_shape(f, name);
            }
            if self.has_builtin(
                &f.decorators,
                bind,
                vn_core::ast::decorator_kind::BuiltinDecoratorKind::Parallel,
            ) {
                self.check_parallel_shape(f, name, exported && at_module_level, bind);
            }
        }
    }
}
