use rustc_hash::FxHashSet;

use super::param_types::compatible_param_type;
use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{Arg, ExprKind};
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::{FunctionParam, Type};

impl<'r> Checker<'r> {
    pub(in super::super) fn record_declared_param_types(
        &mut self,
        rec: &mut Recorder,
        declared: Type,
        instantiated: Type,
        call_id: vn_core::ast::AstId,
    ) {
        if declared == instantiated {
            return;
        }
        let TypeKind::Fn(declared_id) = self.ty_table.get(declared.0) else {
            return;
        };
        let declared_params = self.ty_table.get_function(declared_id).params.clone();
        let Some(recorded) = rec.desugar.call_params.get_mut(&call_id) else {
            return;
        };
        if recorded.len() != declared_params.len() {
            return;
        }
        for (recorded, declared) in recorded.iter_mut().zip(&declared_params) {
            recorded.ty = Type::resolved(declared.ty);
        }
    }

    pub(in super::super) fn validate_call_arguments(
        &mut self,
        rec: &mut Recorder,
        args: &[Arg],
        params: &[FunctionParam],
        range: &SourceRange,
        call_id: vn_core::ast::AstId,
        bind: &BindResult,
    ) {
        rec.desugar.call_params.insert(
            call_id,
            params
                .iter()
                .map(|p| vn_sem::output::CheckedParam {
                    ty: vn_sem::types::Type::resolved(p.ty),
                    optional: p.optional,
                    is_rest: p.is_rest,
                })
                .collect(),
        );
        let (call_info, extra_diags) = analyze_call_args(args, range);
        self.diagnostics.extend(extra_diags);
        let has_named = !call_info.named_labels.is_empty();

        let (has_error, supplied) = if has_named {
            let has_error = self.validate_named_call_arguments(
                rec,
                args,
                params,
                &call_info.named_labels,
                range,
                call_id,
                bind,
            );
            (has_error, None)
        } else {
            self.validate_positional_call_arguments(rec, args, params, range, bind)
        };

        if let (false, Some(supplied)) = (has_error, supplied) {
            let required_count = params.iter().filter(|p| !p.optional && !p.is_rest).count();
            let has_rest = params.last().is_some_and(|p| p.is_rest);

            if supplied < required_count {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::TypeMismatch,
                        format!(
                            "expected at least {} arguments, but got {}",
                            required_count, supplied
                        ),
                    )
                    .with_range(*range),
                );
            } else if supplied > params.len() && !has_rest {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::TypeMismatch,
                        format!(
                            "expected at most {} arguments, but got {}",
                            params.len(),
                            supplied
                        ),
                    )
                    .with_range(*range),
                );
            }
        }
    }

    fn validate_positional_call_arguments(
        &mut self,
        rec: &mut Recorder,
        args: &[Arg],
        params: &[FunctionParam],
        range: &SourceRange,
        bind: &BindResult,
    ) -> (bool, Option<usize>) {
        let mut supplied: Vec<(Type, Option<Type>, vn_core::ast::ExprId, bool)> = Vec::new();
        let mut known_count = true;
        for arg in args {
            let expr = match arg {
                Arg::Positional(e) | Arg::Spread(e) => *e,
                Arg::Named { value, .. } => *value,
            };
            match self.infer_arg_type(rec, arg, bind) {
                Ok(Supplied::One(ty)) => supplied.push((ty, None, expr, false)),
                Ok(Supplied::Each(types)) => {
                    supplied.extend(types.into_iter().map(|ty| (ty, None, expr, false)));
                }
                Ok(Supplied::Some(ty, inner)) => {
                    known_count = false;
                    supplied.push((ty, inner, expr, !ty.is_error()));
                }
                Err(given) => {
                    self.reject_spread(given, *range, bind);
                    return (true, None);
                }
            }
        }
        let count = known_count.then_some(supplied.len());

        for (i, (arg_ty, spread_inner, expr, unbounded)) in supplied.into_iter().enumerate() {
            let param = if i < params.len() {
                Some(&params[i])
            } else if params.last().is_some_and(|p| p.is_rest) {
                params.last()
            } else {
                None
            };

            if unbounded && !param.is_some_and(|p| p.is_rest) {
                self.reject_unbounded_spread(range);
                return (true, None);
            }

            if let Some(param) = param {
                let effective_arg_ty = spread_inner.unwrap_or(arg_ty);
                let param_ty = compatible_param_type(param, &self.ty_table);
                let param_ty = self.accepted_param_type(param, param_ty);

                let param_kind = self.ty_table.get(param_ty.0);
                let param_accepts_array = matches!(param_kind, TypeKind::Array(_))
                    || matches!(param_kind, TypeKind::Union(list) if self
                        .ty_table
                        .get_list(list)
                        .iter()
                        .any(|m| matches!(self.ty_table.get(*m), TypeKind::Array(_))));
                let is_empty_array_arg = effective_arg_ty.is_error()
                    && matches!(
                        &self.ast_arena.expr(expr).kind,
                        ExprKind::Array { elements } if elements.is_empty()
                    )
                    && param_accepts_array;

                if !is_empty_array_arg
                    && !self.value_fits(rec, &param_ty, &effective_arg_ty, Some(expr), Some(bind))
                {
                    let effective_arg_ty_s =
                        effective_arg_ty.display(&self.ty_table, &bind.interner);
                    let param_ty_s = param_ty.display(&self.ty_table, &bind.interner);
                    self.emit(
                        Diagnostic::error(ErrorCode::TypeMismatch, format!(
                            "argument of type '{effective_arg_ty_s}' is not assignable to parameter of type '{param_ty_s}'"
                        ))
                        .with_range(*range),
                    );
                    return (true, None);
                }
            }
        }

        (false, count)
    }

    pub(super) fn reject_unbounded_spread(&mut self, range: &SourceRange) {
        self.emit(
            Diagnostic::error(
                ErrorCode::TypeMismatch,
                "a spread of unknown length can only fill a rest parameter: spread a tuple, or pass the arguments one by one",
            )
            .with_range(*range),
        );
    }

    pub(in crate::checker_expressions) fn infer_arg_type(
        &mut self,
        rec: &mut Recorder,
        arg: &Arg,
        bind: &BindResult,
    ) -> Result<Supplied, Type> {
        match arg {
            Arg::Positional(expr) | Arg::Named { value: expr, .. } => {
                Ok(Supplied::One(self.infer_type(rec, *expr, bind)))
            }
            Arg::Spread(expr) => {
                let arg_ty = self.infer_type(rec, *expr, bind);
                if let vn_core::TypeKind::Tuple(elements) = self.ty_table.get(arg_ty.0) {
                    return Ok(Supplied::Each(
                        self.ty_table
                            .get_list(elements)
                            .iter()
                            .map(|el| Type::resolved(*el))
                            .collect(),
                    ));
                }
                if let Some((plan, elem)) = self.for_of_element(arg_ty, false, bind) {
                    match plan {
                        vn_sem::output::ForOfPlan::Collection { method, .. } => {
                            if let Some(key) = method {
                                rec.desugar.spread_methods.insert(expr.index(), key);
                            }
                            return Ok(Supplied::Some(arg_ty, Some(elem)));
                        }
                        vn_sem::output::ForOfPlan::Entries { .. } => {
                            rec.desugar
                                .spread_methods
                                .insert(expr.index(), vn_core::MemberKey::Entries);
                            return Ok(Supplied::Some(arg_ty, Some(elem)));
                        }
                        vn_sem::output::ForOfPlan::Text => {
                            rec.desugar
                                .spread_methods
                                .insert(expr.index(), vn_core::MemberKey::Chars);
                            return Ok(Supplied::Some(arg_ty, Some(elem)));
                        }
                        vn_sem::output::ForOfPlan::IntRange => {
                            rec.desugar
                                .spread_methods
                                .insert(expr.index(), vn_core::MemberKey::ToArray);
                            return Ok(Supplied::Some(arg_ty, Some(elem)));
                        }
                        vn_sem::output::ForOfPlan::Protocol { .. } => {}
                    }
                }
                if arg_ty.is_error() {
                    return Ok(Supplied::Some(arg_ty, None));
                }
                Err(arg_ty)
            }
        }
    }
}

impl Checker<'_> {
    pub(in crate::checker_expressions) fn reject_spread(
        &mut self,
        given: Type,
        range: SourceRange,
        bind: &BindResult,
    ) {
        let to_array = vn_core::MemberKey::ToArray.name();
        let hint = if self.find_member_info(&given, to_array, bind).is_some() {
            format!(": copy its elements with `{to_array}()`")
        } else if self.for_of_element(given, false, bind).is_some() {
            ": walk it with `for ... of`".to_string()
        } else {
            String::new()
        };
        let given = given.display(&self.ty_table, &bind.interner);
        self.emit(
            Diagnostic::error(
                ErrorCode::TypeMismatch,
                format!(
                    "spread needs an array, tuple, Set, Map, string or Range, got '{given}'{hint}"
                ),
            )
            .with_range(range),
        );
    }
}

pub(in crate::checker_expressions) enum Supplied {
    One(Type),
    Each(Vec<Type>),
    Some(Type, Option<Type>),
}

struct CallArgAnalysis<'a> {
    named_labels: FxHashSet<&'a str>,
}

fn analyze_call_args<'a>(
    args: &'a [Arg],
    range: &SourceRange,
) -> (CallArgAnalysis<'a>, vn_core::DiagnosticBag) {
    let mut named_labels = FxHashSet::default();
    let mut seen_named_arg = false;
    let mut reported_named_order_error = false;
    let mut extra_diags = vn_core::DiagnosticBag::new();

    for arg in args {
        match arg {
            Arg::Named { label, .. } => {
                seen_named_arg = true;
                named_labels.insert(label.as_str());
            }
            Arg::Positional(_) if seen_named_arg && !reported_named_order_error => {
                extra_diags.error(
                    ErrorCode::InvalidExpression,
                    "positional argument cannot follow a named argument",
                    *range,
                );
                reported_named_order_error = true;
            }
            Arg::Spread(_) | Arg::Positional(_) => {}
        }
    }

    (CallArgAnalysis { named_labels }, extra_diags)
}
