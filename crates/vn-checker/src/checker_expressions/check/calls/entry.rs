use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use crate::checker_generics::{build_call_mapping, check_call_type_arg_arity, fn_type_param_names};
use crate::generic_substitution::map_generics_cached;
use vn_core::ast::{Arg, ExprId, ExprKind, TypeNode};
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::{FunctionParam, Type};

impl<'r> Checker<'r> {
    pub(in super::super) fn check_call_expr(
        &mut self,
        rec: &mut Recorder,
        callee: ExprId,
        args: &[Arg],
        type_args: &[TypeNode],
        range: &SourceRange,
        call_id: vn_core::ast::AstId,
        bind: &BindResult,
    ) {
        for arg in type_args {
            self.check_type_names(arg, bind);
        }
        let arena = self.ast_arena;
        if let ExprKind::Identifier { name } = &arena.expr(callee).kind {
            let name = bind.interner.resolve(*name);
            if vn_core::LangPrimitive::of(name).is_some() {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::NotCallable,
                        format!(
                            "'{name}' is a type, not a function: convert with 'value as {name}'"
                        ),
                    )
                    .with_range(*range),
                );
                for arg in args {
                    let (Arg::Positional(e) | Arg::Spread(e) | Arg::Named { value: e, .. }) = arg;
                    self.check_expr(rec, *e, bind);
                }
                return;
            }
        }
        if matches!(arena.expr(callee).kind, ExprKind::Super) {
            self.check_super_call(rec, args, range, call_id, bind);
        }
        self.cursor.callee_position = true;
        self.check_expr(rec, callee, bind);
        self.cursor.callee_position = false;
        self.record_extension_call(rec, callee, range, bind);

        let callee_ty_raw = self.infer_type(rec, callee, bind);
        let callee_ty =
            callee_ty_raw.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        let callee_kind = self.ty_table.get(callee_ty.0);
        if self.reject_unknown_operand(&callee_ty, "call", *range) {
            for arg in args {
                let (Arg::Positional(e) | Arg::Spread(e) | Arg::Named { value: e, .. }) = arg;
                self.check_expr(rec, *e, bind);
            }
            return;
        }

        let callee_sid: Option<usize> = match &arena.expr(callee).kind {
            ExprKind::Identifier { name } => bind
                .scopes
                .get(self.cursor.current_scope)
                .resolve(*name, &bind.scopes),
            ExprKind::Member {
                object,
                property,
                computed: false,
                ..
            } => {
                if let ExprKind::Identifier { name: prop } = &arena.expr(*property).kind {
                    let prop_name = bind.interner.resolve(*prop);
                    let obj_ty = self.infer_type(rec, *object, bind);
                    if let Some((_, auth)) = self.find_member_info(&obj_ty, prop_name, bind) {
                        self.check_member_callee(&auth, prop_name, *range);
                    }
                    None
                } else {
                    None
                }
            }
            ExprKind::IntLiteral { .. }
            | ExprKind::FloatLiteral { .. }
            | ExprKind::BigIntLiteral { .. }
            | ExprKind::DecimalLiteral { .. }
            | ExprKind::StrLiteral { .. }
            | ExprKind::CharLiteral { .. }
            | ExprKind::BoolLiteral { .. }
            | ExprKind::NullLiteral
            | ExprKind::Template { .. }
            | ExprKind::TaggedTemplate { .. }
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::ImportMeta(_)
            | ExprKind::Super
            | ExprKind::Array { .. }
            | ExprKind::Object { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::New { .. }
            | ExprKind::Function { .. }
            | ExprKind::Arrow { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Paren { .. }
            | ExprKind::Await { .. }
            | ExprKind::Yield { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::Try { .. }
            | ExprKind::As { .. }
            | ExprKind::Match { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => None,
        };
        if let (ExprKind::Identifier { name }, Some(sid)) = (&arena.expr(callee).kind, callee_sid)
            && bind.arena.get(sid).kind == vn_sem::symbol::SymbolKind::Class
        {
            let name = bind.interner.resolve(*name);
            self.emit(
                Diagnostic::error(
                    ErrorCode::NotCallable,
                    format!("'{name}' is a class: construct it with `new {name}(...)`"),
                )
                .with_range(*range),
            );
        }
        self.check_pure_callee(callee_sid, *range, bind);

        let holds_value = self.callee_is_value_binding(callee, bind);
        let is_member = matches!(arena.expr(callee).kind, ExprKind::Member { .. });
        if (holds_value || is_member)
            && !callee_ty.is_error()
            && !self.is_callable(callee_kind, bind)
        {
            self.emit(
                Diagnostic::error(
                    ErrorCode::NotCallable,
                    format!(
                        "type '{}' is not callable",
                        callee_ty.display(&self.ty_table, &bind.interner)
                    ),
                )
                .with_range(*range),
            );
        }

        let mut uninferred: Vec<std::sync::Arc<str>> = Vec::new();
        let effective_callee_ty = if let TypeKind::Fn(fid) = callee_kind {
            let ft = self.ty_table.get_function(fid).clone();
            check_call_type_arg_arity(callee, type_args, &ft, self, range, bind);
            let (mapping, missing) =
                build_call_mapping(call_id, callee, type_args, args, &ft, self, rec, bind);
            uninferred = missing;
            let type_params = fn_type_param_names(callee, &ft, self, bind);
            if !type_params.is_empty() {
                let chosen = type_params
                    .iter()
                    .map(|param| {
                        mapping
                            .get(param)
                            .copied()
                            .filter(|chosen| !chosen.is_error())
                            .unwrap_or(Type::Undetermined)
                    })
                    .collect();
                rec.desugar.call_type_args.insert(call_id, chosen);
                if holds_value
                    || is_member
                    || !matches!(arena.expr(callee).kind, ExprKind::Identifier { .. })
                    || callee_sid.is_some_and(|sid| bind.arena.get(sid).takes_type_args)
                {
                    rec.desugar.typed_calls.insert(call_id);
                }
            }
            if self.returns_caller_chosen_type(&ft, &type_params, &mapping) {
                let result = map_generics_cached(self, &Type::resolved(ft.return_type), &mapping);
                if !self.open_parameters(result, bind).is_empty()
                    && !rec.decoder_returns.contains(&call_id)
                {
                    self.emit(Diagnostic::error(ErrorCode::InvalidAsCast,
                        "decoding requires a concrete result type; an unresolved type parameter has no runtime contract")
                        .with_range(*range));
                }
                if self.reaches_interface(result, bind) {
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::InvalidAsCast,
                            "decoding cannot produce an interface: an interface is satisfied by a class, not by decoded data; decode into a `type` or a class",
                        )
                        .with_range(*range),
                    );
                }
                if self.reaches_checked_struct(result, bind) {
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::InvalidAsCast,
                            "decoding cannot build a struct that checks its own fields: its constructor would not run; decode the data into a `type` and build the struct with `new`",
                        )
                        .with_range(*range),
                    );
                }
                if self.reaches_unknown(result) {
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::InvalidAsCast,
                            "decoding cannot produce `unknown`: the data has a shape and the result type must say it; decode into a `type` or a class",
                        )
                        .with_range(*range),
                    );
                }
                rec.desugar.decoded_calls.insert(call_id);
            }
            self.check_type_param_constraints(&ft, &mapping, range, bind);
            self.reject_deferred_open_result(&ft, &mapping, *range, bind);
            let by_atom: rustc_hash::FxHashMap<vn_core::Atom, Type> = mapping
                .iter()
                .map(|(name, ty)| (vn_core::Atom::of(name), *ty))
                .collect();
            callee_ty
                .instantiate_signature(&by_atom, &mut *std::sync::Arc::make_mut(&mut self.ty_table))
        } else {
            callee_ty
        };

        if let ExprKind::Member { property, .. } = &arena.expr(callee).kind {
            let property = *property;
            self.record_type(
                rec,
                arena.expr(property).range.start.offset,
                effective_callee_ty,
            );
        } else {
            self.record_type(
                rec,
                arena.expr(callee).range.start.offset,
                effective_callee_ty,
            );
        }

        let effective_kind = self.ty_table.get(effective_callee_ty.0);
        let params_for_context: Vec<FunctionParam> = if let TypeKind::Fn(fid) = effective_kind {
            self.ty_table.get_function(fid).params.clone()
        } else {
            vec![]
        };
        let arguments_mark = self.diagnostics_mark();
        self.check_call_args_with_context(rec, args, &params_for_context, bind);

        if let TypeKind::Fn(fid) = effective_kind {
            let params = self.ty_table.get_function(fid).params.clone();
            self.validate_call_arguments(rec, args, &params, range, call_id, bind);
            self.record_declared_param_types(rec, callee_ty, effective_callee_ty, call_id);
        }
        if !self.errors_since(arguments_mark) {
            for name in &uninferred {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::TypeAnnotationRequired,
                        format!(
                            "cannot infer type parameter '{name}': pass it explicitly, as in `f<Type>(...)`"
                        ),
                    )
                    .with_range(*range),
                );
            }
        }

        if rec.enabled
            && let TypeKind::Fn(fid) = effective_kind
        {
            let ft = self.ty_table.get_function(fid).clone();
            let callee_name = match &arena.expr(callee).kind {
                ExprKind::Identifier { name } => {
                    Some(std::sync::Arc::from(bind.interner.resolve(*name)))
                }
                ExprKind::Member { property, .. } => {
                    if let ExprKind::Identifier { name } = &arena.expr(*property).kind {
                        Some(std::sync::Arc::from(bind.interner.resolve(*name)))
                    } else {
                        None
                    }
                }
                ExprKind::IntLiteral { .. }
                | ExprKind::FloatLiteral { .. }
                | ExprKind::BigIntLiteral { .. }
                | ExprKind::DecimalLiteral { .. }
                | ExprKind::StrLiteral { .. }
                | ExprKind::CharLiteral { .. }
                | ExprKind::BoolLiteral { .. }
                | ExprKind::NullLiteral
                | ExprKind::Template { .. }
                | ExprKind::TaggedTemplate { .. }
                | ExprKind::Missing
                | ExprKind::This
                | ExprKind::ImportMeta(_)
                | ExprKind::Super
                | ExprKind::Array { .. }
                | ExprKind::Object { .. }
                | ExprKind::Unary { .. }
                | ExprKind::Update { .. }
                | ExprKind::Binary { .. }
                | ExprKind::Logical { .. }
                | ExprKind::Assign { .. }
                | ExprKind::Conditional { .. }
                | ExprKind::Call { .. }
                | ExprKind::New { .. }
                | ExprKind::Function { .. }
                | ExprKind::Arrow { .. }
                | ExprKind::Sequence { .. }
                | ExprKind::Paren { .. }
                | ExprKind::Await { .. }
                | ExprKind::Yield { .. }
                | ExprKind::Spread { .. }
                | ExprKind::Pipeline { .. }
                | ExprKind::Range { .. }
                | ExprKind::NonNull { .. }
                | ExprKind::Try { .. }
                | ExprKind::As { .. }
                | ExprKind::Match { .. }
                | ExprKind::Is { .. }
                | ExprKind::With { .. }
                | ExprKind::MetaAccess { .. } => None,
            };
            let params = ft
                .params
                .iter()
                .map(|p| vn_sem::semantic_info::CallParamInfo {
                    name: p.name.clone(),
                    ty: Type::resolved(p.ty),
                    optional: p.optional,
                    is_rest: p.is_rest,
                })
                .collect();

            let mut arg_to_param_map = Vec::with_capacity(args.len());
            for (i, arg) in args.iter().enumerate() {
                match arg {
                    Arg::Named { label, .. } => {
                        if let Some(pos) = ft
                            .params
                            .iter()
                            .position(|p| p.name.as_deref() == Some(label.as_str()))
                        {
                            arg_to_param_map.push(pos);
                        } else {
                            arg_to_param_map.push(i);
                        }
                    }
                    Arg::Positional(_) | Arg::Spread(_) => {
                        arg_to_param_map.push(i);
                    }
                }
            }

            let call_res = vn_sem::semantic_info::CallResolution {
                callee_name,
                params,
                return_ty: Type::resolved(ft.return_type),
                arg_to_param_map,
            };
            rec.call_resolutions
                .insert(range.start.offset, call_res.clone());
            rec.call_resolutions
                .insert(arena.expr(callee).range.start.offset, call_res);
        }

        self.forget_after_call(rec, bind);
    }
}
