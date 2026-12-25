use super::*;

impl<'r> Checker<'r> {
    pub(in super::super) fn check_new(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        callee: ExprId,
        args: &[vn_core::ast::Arg],
        range: vn_core::SourceRange,
        arena: &vn_core::ast::AstArena,
        bind: &BindResult,
    ) {
        if self.cursor.pure_scope.is_some() {
            self.forbid_pure(
                "allocate with 'new' (constructors cannot prove purity)",
                range,
            );
        }
        self.check_expr(rec, callee, bind);
        let constructed = self.infer_type(rec, callee, bind);
        self.reject_unknown_operand(&constructed, "construct from", range);
        let is_class = constructed.builtin_of(&self.ty_table) == Some(vn_core::BuiltinType::Class);
        if !is_class
            && !constructed.is_error()
            && constructed != vn_sem::types::Type::Unknown
            && !self.names_only_a_type(rec, callee, bind)
        {
            self.emit(
                vn_core::Diagnostic::error(
                    vn_core::ErrorCode::NotCallable,
                    format!(
                        "type '{}' is not a class: 'new' only constructs a class",
                        constructed.display(&self.ty_table, &bind.interner)
                    ),
                )
                .with_range(range),
            );
        }
        let class = is_class
            .then(|| constructed.builtin_arg(0, &self.ty_table))
            .and_then(|instance| self.class_of(&instance, bind));
        let is_abstract = class.as_ref().is_some_and(|class| {
            vn_sem::bind::BindView::new(bind, self.resolver)
                .class_entry(&class.name, class.origin.as_deref())
                .is_some_and(|entry| entry.is_abstract)
        });
        if is_abstract && let Some(class) = &class {
            self.emit(
                vn_core::Diagnostic::error(
                    vn_core::ErrorCode::AbstractMethodNotImplemented,
                    format!("cannot instantiate abstract class '{}'", class.name),
                )
                .with_range(range),
            );
        }
        let instance = self.infer_type(rec, expr, bind);
        if let Some(class) = self.class_of(&instance, bind) {
            self.check_new_field_visibility(&class, args, bind);
            self.check_member_visibility(
                &class,
                vn_core::TokenKind::Constructor.as_str(),
                &range,
                bind,
            );
        }
        let expected = self
            .expected_for(expr)
            .map(|ty| ty.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table)));
        if expected != Some(instance) {
            self.check_generic_type_use(
                &vn_sem::bind::GenericTypeUse {
                    range,
                    scope: self.cursor.current_scope,
                    ty: instance,
                },
                bind,
            );
        }
        if let ExprKind::New { type_args, .. } = &arena.expr(expr).kind
            && !type_args.is_empty()
            && let Some(class) = &class
        {
            let accepted = self.declared_params(&class.name, class.origin.as_deref(), bind);
            let required = accepted.iter().filter(|(_, d)| d.is_none()).count();
            if !(required..=accepted.len()).contains(&type_args.len()) {
                self.emit(
                    vn_core::Diagnostic::error(
                        vn_core::ErrorCode::WrongTypeArgCount,
                        format!(
                            "wrong number of type arguments: expected {} but got {}",
                            accepted.len(),
                            type_args.len()
                        ),
                    )
                    .with_range(range),
                );
            }
        }
        let instantiated = match &class {
            Some(class) => self.require_instantiation(&instance, class, range, bind),
            None => false,
        };
        let synthesized = self.synthesized_ctor_params(rec, expr, bind);
        let validate = instantiated && synthesized.is_some();
        let params = synthesized.unwrap_or_default();
        self.check_call_args_with_context(rec, args, &params, bind);
        if validate {
            self.validate_call_arguments(rec, args, &params, &range, expr.index(), bind);
        }
        self.forget_closure_args(rec, args, bind);
        self.forget_all_members();
    }

    fn require_instantiation(
        &mut self,
        instance: &vn_sem::types::Type,
        class: &super::super::members_assign::ClassRef,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) -> bool {
        let uninstantiated = matches!(self.ty_table.get(instance.0), vn_core::TypeKind::Named(..));
        if !uninstantiated
            || self
                .declared_params(&class.name, class.origin.as_deref(), bind)
                .is_empty()
        {
            return true;
        }
        let name = &class.name;
        self.emit(
            vn_core::Diagnostic::error(
                vn_core::ErrorCode::TypeArgInferenceFailed,
                format!(
                    "cannot infer the type arguments of '{name}' from this call; write them: new {name}<...>(...)"
                ),
            )
            .with_range(range),
        );
        false
    }
}
