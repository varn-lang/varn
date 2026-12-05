use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use rustc_hash::FxHashSet;
use vn_core::ast::Arg;
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::{FunctionParam, Type};

impl<'r> Checker<'r> {
    pub(super) fn validate_named_call_arguments(
        &mut self,
        rec: &mut Recorder,
        args: &[Arg],
        params: &[FunctionParam],
        named_labels: &FxHashSet<&str>,
        range: &SourceRange,
        call_id: vn_core::ast::AstId,
        bind: &BindResult,
    ) -> bool {
        let mut positional_param_idx = 0usize;
        let mut has_error = false;

        let mut mapping = vec![None; params.len()];

        for arg in args {
            let (label_opt, arg_ty) = match arg {
                Arg::Named { label, value } => {
                    let expected = params
                        .iter()
                        .find(|p| p.name.as_deref() == Some(label.as_str()))
                        .map(|p| Type::resolved(p.ty));
                    (
                        Some(label.as_str()),
                        self.with_expected(expected, |c| c.infer_type(rec, *value, bind)),
                    )
                }
                Arg::Positional(e) => (None, self.infer_type(rec, *e, bind)),
                Arg::Spread(e) => {
                    let source = Arg::Spread(*e);
                    if let Ok(super::arg_validation::Supplied::Each(types)) =
                        self.infer_arg_type(rec, &source, bind)
                    {
                        for ty in types {
                            let index = positional_param_idx;
                            positional_param_idx += 1;
                            let Some(param) = params.get(index).filter(|p| !p.is_rest) else {
                                self.reject_unbounded_spread(range);
                                has_error = true;
                                break;
                            };
                            let expected =
                                self.accepted_param_type(param, Type::resolved(param.ty));
                            if mapping[index].is_some()
                                || !self.value_fits(rec, &expected, &ty, Some(*e), Some(bind))
                            {
                                self.reject_tuple_slot(param, &ty, range, bind);
                                has_error = true;
                            }
                            mapping[index] = args.iter().position(|a| std::ptr::eq(a, arg));
                        }
                        continue;
                    }
                    let rest = params.last().filter(|p| p.is_rest);
                    let filled = params
                        .iter()
                        .enumerate()
                        .skip(positional_param_idx)
                        .filter(|(_, p)| !p.is_rest)
                        .all(|(_, p)| {
                            p.name
                                .as_deref()
                                .is_some_and(|name| named_labels.contains(name))
                        });
                    let Some(rest) = rest.filter(|_| filled) else {
                        self.reject_unbounded_spread(range);
                        has_error = true;
                        continue;
                    };
                    has_error |= self.check_spread_into_rest(rec, *e, rest, range, bind);
                    let idx = params.len() - 1;
                    if mapping[idx].is_none()
                        && let Some(arg_idx) = args.iter().position(|a| std::ptr::eq(a, arg))
                    {
                        mapping[idx] = Some(arg_idx);
                    }
                    continue;
                }
            };

            let (param_ty, param_idx) = if let Some(lbl) = label_opt {
                if let Some((i, p)) = params
                    .iter()
                    .enumerate()
                    .find(|(_, p)| p.name.as_deref() == Some(lbl))
                {
                    (
                        Some(self.accepted_param_type(p, Type::resolved(p.ty))),
                        Some(i),
                    )
                } else {
                    (None, None)
                }
            } else {
                while positional_param_idx < params.len()
                    && params[positional_param_idx]
                        .name
                        .as_deref()
                        .is_some_and(|name| named_labels.contains(name))
                {
                    positional_param_idx += 1;
                }
                let index = positional_param_idx;
                positional_param_idx += 1;
                let rest = params
                    .len()
                    .checked_sub(1)
                    .filter(|last| params[*last].is_rest);
                match rest.filter(|last| index >= *last) {
                    Some(last) => {
                        let element = super::param_types::compatible_param_type(
                            &params[last],
                            &self.ty_table,
                        );
                        (Some(element), (index == last).then_some(last))
                    }
                    None => match params.get(index) {
                        Some(p) => (
                            Some(self.accepted_param_type(p, Type::resolved(p.ty))),
                            Some(index),
                        ),
                        None => {
                            self.emit(
                                Diagnostic::error(
                                    ErrorCode::TypeMismatch,
                                    format!("expected at most {} arguments", params.len()),
                                )
                                .with_range(*range),
                            );
                            has_error = true;
                            (None, None)
                        }
                    },
                }
            };

            let taken = param_idx.is_some_and(|idx| mapping[idx].is_some());
            if let Some(problem) =
                super::param_types::named_slot_problem(label_opt, param_idx, taken)
            {
                self.emit(Diagnostic::error(ErrorCode::TypeMismatch, problem).with_range(*range));
                has_error = true;
            }
            if let Some(idx) = param_idx
                && let Some(arg_idx) = args.iter().position(|a| std::ptr::eq(a, arg))
            {
                mapping[idx] = Some(arg_idx);
            }

            if let Some(param_ty) = param_ty {
                let expr = match arg {
                    Arg::Positional(e) | Arg::Spread(e) => *e,
                    Arg::Named { value, .. } => *value,
                };
                if !self.value_fits(rec, &param_ty, &arg_ty, Some(expr), Some(bind)) {
                    let arg_ty_s = arg_ty.display(&self.ty_table, &bind.interner);
                    let param_ty_s = param_ty.display(&self.ty_table, &bind.interner);
                    let msg = if let Some(lbl) = label_opt {
                        format!(
                            "named argument '{lbl}' of type '{arg_ty_s}' is not assignable to parameter of type '{param_ty_s}'"
                        )
                    } else {
                        format!(
                            "argument of type '{arg_ty_s}' is not assignable to parameter of type '{param_ty_s}'"
                        )
                    };
                    self.emit(Diagnostic::error(ErrorCode::TypeMismatch, msg).with_range(*range));
                    has_error = true;
                }
            }
        }

        if !has_error {
            for (param, _) in params
                .iter()
                .zip(&mapping)
                .filter(|(p, given)| given.is_none() && !p.optional && !p.is_rest)
            {
                let name = param.name.as_deref().unwrap_or("_");
                self.emit(
                    Diagnostic::error(
                        ErrorCode::TypeMismatch,
                        format!("the required parameter '{name}' is not given"),
                    )
                    .with_range(*range),
                );
                has_error = true;
            }
        }

        rec.call_mappings.insert(call_id, mapping);

        has_error
    }

    fn reject_tuple_slot(
        &mut self,
        param: &FunctionParam,
        given: &Type,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        let name = param.name.as_deref().unwrap_or("_");
        let given = given.display(&self.ty_table, &bind.interner);
        self.emit(
            Diagnostic::error(
                ErrorCode::TypeMismatch,
                format!("the spread cannot give '{given}' to the parameter '{name}'"),
            )
            .with_range(*range),
        );
    }

    fn check_spread_into_rest(
        &mut self,
        rec: &mut Recorder,
        expr: vn_core::ast::ExprId,
        rest: &FunctionParam,
        range: &SourceRange,
        bind: &BindResult,
    ) -> bool {
        let given = match self.infer_arg_type(rec, &Arg::Spread(expr), bind) {
            Ok(super::arg_validation::Supplied::One(ty)) => vec![ty],
            Ok(super::arg_validation::Supplied::Each(types)) => types,
            Ok(super::arg_validation::Supplied::Some(_, element)) => element.into_iter().collect(),
            Err(given) if given.is_unresolved() => return false,
            Err(given) => {
                let given = given.display(&self.ty_table, &bind.interner);
                self.emit(
                    Diagnostic::error(
                        ErrorCode::TypeMismatch,
                        format!(
                            "spread argument must be an array, tuple, Set, Map, string or Range, got '{given}': lazy iterators use for-in or toArray()"
                        ),
                    )
                    .with_range(*range),
                );
                return true;
            }
        };
        let element = super::param_types::compatible_param_type(rest, &self.ty_table);
        for ty in given {
            if !self.value_fits(rec, &element, &ty, Some(expr), Some(bind)) {
                let ty = ty.display(&self.ty_table, &bind.interner);
                let element = element.display(&self.ty_table, &bind.interner);
                self.emit(
                    Diagnostic::error(
                        ErrorCode::TypeMismatch,
                        format!(
                            "argument of type '{ty}' is not assignable to parameter of type '{element}'"
                        ),
                    )
                    .with_range(*range),
                );
                return true;
            }
        }
        false
    }
}
