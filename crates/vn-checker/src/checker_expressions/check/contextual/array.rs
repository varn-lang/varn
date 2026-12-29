use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ArrayEl, ExprId, ExprKind};
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn sequence_is_tuple(
        &mut self,
        expr: ExprId,
        bind: &BindResult,
    ) -> Option<Option<Vec<Type>>> {
        let ExprKind::Array { elements } = &self.ast_arena.expr(expr).kind else {
            return None;
        };
        let positional = self.infer.positional_tuples.contains(&expr.index());
        let Some(expected) = self.expected_for(expr) else {
            return positional.then_some(None);
        };
        let arity = elements.len();
        let mut tuples = Vec::new();
        let mut array_expected = false;
        for shape in self.shapes_of(&expected, bind) {
            match self.ty_table.get(shape.0) {
                TypeKind::Tuple(list) => tuples.push(self.ty_table.get_list(list).to_vec()),
                TypeKind::Array(_) => array_expected = true,
                TypeKind::Generic(..) => {
                    array_expected |= shape.sequence_element(&self.ty_table).is_some();
                }
                TypeKind::Primitive(_)
                | TypeKind::Unique(..)
                | TypeKind::Literal(_)
                | TypeKind::This
                | TypeKind::Union(_)
                | TypeKind::Named(..)
                | TypeKind::Fn(_)
                | TypeKind::Record(_)
                | TypeKind::Interface(_)
                | TypeKind::EnumVariant { .. }
                | TypeKind::TypePredicate { .. } => {}
            }
        }
        if array_expected {
            return None;
        }
        if tuples.is_empty() {
            return positional.then_some(None);
        }
        let mut matching = tuples.into_iter().filter(|slots| slots.len() == arity);
        let slots = matching.next().filter(|_| matching.next().is_none());
        Some(slots.map(|slots| slots.into_iter().map(Type::resolved).collect()))
    }

    pub(in super::super) fn check_tuple_with_context(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        elements: &[ArrayEl],
        slots: Option<Vec<Type>>,
        bind: &BindResult,
    ) {
        for (index, element) in elements.iter().enumerate() {
            match element {
                ArrayEl::Expr(e) => {
                    let slot = slots.as_ref().and_then(|slots| slots.get(index).copied());
                    self.with_expected(slot, |c| c.check_expr(rec, *e, bind));
                }
                ArrayEl::Spread(e) => {
                    self.check_expr(rec, *e, bind);
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::TypeMismatch,
                            "a tuple lists each of its elements: `...` builds an array",
                        )
                        .with_range(self.ast_arena.expr(*e).range),
                    );
                }
                ArrayEl::Hole => {
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::InvalidStatement,
                            vn_core::ForeignForm::ArrayHole.message(),
                        )
                        .with_range(self.ast_arena.expr(expr).range),
                    );
                }
            }
        }
        let tuple = self.infer_tuple(rec, elements, slots.as_deref(), bind);
        rec.adopt_literal(expr.index(), tuple);
    }

    pub(in super::super) fn check_array_with_context(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        elements: &[ArrayEl],
        bind: &BindResult,
    ) {
        let elem_expected = self.expected_for(expr).and_then(|expected| {
            let mut arrays = self
                .shapes_of(&expected, bind)
                .into_iter()
                .filter_map(|shape| match self.ty_table.get(shape.0) {
                    TypeKind::Array(inner) => Some(Type::resolved(inner)),
                    TypeKind::Generic(..) => shape.sequence_element(&self.ty_table),
                    TypeKind::Primitive(_)
                    | TypeKind::Unique(..)
                    | TypeKind::Literal(_)
                    | TypeKind::This
                    | TypeKind::Union(_)
                    | TypeKind::Tuple(_)
                    | TypeKind::Named(..)
                    | TypeKind::Fn(_)
                    | TypeKind::Record(_)
                    | TypeKind::Interface(_)
                    | TypeKind::EnumVariant { .. }
                    | TypeKind::TypePredicate { .. } => None,
                });
            let first = arrays.next()?;
            arrays.next().is_none().then_some(first)
        });

        if elements.is_empty() && elem_expected.is_none() {
            self.emit(
                Diagnostic::error(
                    ErrorCode::UntypedEmptyArray,
                    "an empty array literal has no element type; annotate it, e.g. `let a: int[] = []`",
                )
                .with_range(self.ast_arena.expr(expr).range),
            );
            rec.adopted_literals.insert(expr.index(), Type::Error);
        }

        let mut fits = true;
        for el in elements {
            match el {
                ArrayEl::Expr(e) => {
                    self.with_expected(elem_expected, |c| c.check_expr(rec, *e, bind));
                    self.require_value(rec, *e, bind);
                    if let Some(expected) = &elem_expected {
                        let actual = self.infer_type(rec, *e, bind);

                        if !actual.is_error()
                            && !self.value_fits(rec, expected, &actual, Some(*e), Some(bind))
                        {
                            fits = false;
                            let (actual_s, expected_s) =
                                actual.display_pair(&expected, &self.ty_table, &bind.interner);
                            self.emit(
                                Diagnostic::error(ErrorCode::TypeMismatch, format!(
                                    "type mismatch: array element is '{actual_s}', expected '{expected_s}'"
                                ))
                                .with_range(self.ast_arena.expr(*e).range),
                            );
                        }
                    }
                }
                ArrayEl::Spread(e) => {
                    self.check_expr(rec, *e, bind);
                    let spread_ty = self.infer_type(rec, *e, bind);
                    if let Some(expected) = &elem_expected {
                        fits &= self.spread_fits(rec, expected, *e, bind);
                    }
                    if self.reject_unknown_operand(
                        &spread_ty,
                        "spread",
                        self.ast_arena.expr(*e).range,
                    ) {
                        continue;
                    }
                    let spread = vn_core::ast::Arg::Spread(*e);
                    if let Err(given) = self.infer_arg_type(rec, &spread, bind) {
                        self.reject_spread(given, self.ast_arena.expr(*e).range, bind);
                    }
                }
                ArrayEl::Hole => {
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::InvalidStatement,
                            vn_core::ForeignForm::ArrayHole.message(),
                        )
                        .with_range(self.ast_arena.expr(expr).range),
                    );
                }
            }
        }
        if let Some(element) = elem_expected.filter(|_| fits && self.expects_an_array(expr, bind)) {
            let built = Type::array(element, std::sync::Arc::make_mut(&mut self.ty_table));
            rec.adopt_literal(expr.index(), built);
        }
    }

    fn expects_an_array(&mut self, expr: ExprId, bind: &BindResult) -> bool {
        self.expected_for(expr).is_some_and(|expected| {
            self.shapes_of(&expected, bind)
                .iter()
                .any(|shape| matches!(self.ty_table.get(shape.0), TypeKind::Array(_)))
        })
    }
}
