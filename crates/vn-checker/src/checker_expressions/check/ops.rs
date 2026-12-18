use super::const_int::overflows_int_literal;
use super::operator_capability::ResolvedOperator;
use super::Checker;
use crate::checker::recorder::Recorder;
use vn_core::ast::operators::UnaryOp;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::{BinOp, Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::TypeContext;
mod instantiation;

impl<'r> Checker<'r> {
    pub(super) fn check_unary(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        op: UnaryOp,
        operand: ExprId,
        arena: &vn_core::ast::AstArena,
        bind: &BindResult,
    ) {
        self.check_expr(rec, operand, bind);
        if op == UnaryOp::Not {
            self.require_condition(rec, operand, bind);
        } else {
            let operand_ty = self.infer_type(rec, operand, bind);
            if self.reject_unknown_operand(&operand_ty, "operate on", arena.expr(expr).range) {
                return;
            }
        }
        let overloaded = self.check_unary_capability(rec, expr, op, operand, bind);
        match op {
            UnaryOp::Minus if !overloaded => {
                self.require_signed(rec, operand, "this operator", bind)
            }
            UnaryOp::Plus if !overloaded => {
                self.require_number(rec, operand, "this operator", bind)
            }
            UnaryOp::BitNot if !overloaded => self.require_int(rec, operand, "this operator", bind),
            UnaryOp::Minus | UnaryOp::Plus | UnaryOp::BitNot | UnaryOp::Not => {}
        }
        if overflows_int_literal(expr, arena) && !overflows_int_literal(operand, arena) {
            self.report_int_overflow(expr);
        }
    }

    fn reject_constant_integer_fault(
        &mut self,
        rec: &mut Recorder,
        op: BinOp,
        left: ExprId,
        right: ExprId,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let mut nodes = Vec::new();
        let Some(operand) =
            vn_sem::types::numeric_literal::const_int_literal(self.ast_arena, right, &mut nodes)
        else {
            return;
        };
        let (reason, faults) = match op {
            BinOp::Div | BinOp::Mod => ("division by zero", operand == 0),
            BinOp::Pow => ("a negative integer exponent", operand < 0),
            BinOp::Shl | BinOp::Shr | BinOp::Ushr => (
                "a shift amount outside 0..=63",
                !(0..=63).contains(&operand)
                    && self.infer_type(rec, left, bind) == vn_sem::types::Type::Int,
            ),
            BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::BitAnd
            | BinOp::BitOr
            | BinOp::BitXor
            | BinOp::In => return,
        };
        if !faults || !self.infer_type(rec, left, bind).is_integer() {
            return;
        }
        self.emit(
            Diagnostic::error(
                ErrorCode::ConstantIntegerFault,
                format!("this integer operation always fails at runtime: {reason}"),
            )
            .with_range(range),
        );
    }

    pub(super) fn check_binary(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        left: ExprId,
        right: ExprId,
        op: BinOp,
        range: vn_core::SourceRange,
        arena: &vn_core::ast::AstArena,
        bind: &BindResult,
    ) {
        let is_sequence =
            |e: ExprId| matches!(arena.expr(e).kind, vn_core::ast::ExprKind::Array { .. });
        let compared = matches!(op, BinOp::Eq | BinOp::Ne);
        match (compared, is_sequence(left), is_sequence(right)) {
            (true, true, false) => {
                self.check_expr(rec, right, bind);
                let other = self.infer_type(rec, right, bind);
                self.with_expected(Some(other), |c| c.check_expr(rec, left, bind));
            }
            (true, false, true) => {
                self.check_expr(rec, left, bind);
                let other = self.infer_type(rec, left, bind);
                self.with_expected(Some(other), |c| c.check_expr(rec, right, bind));
            }
            (true, true, true) | (true, false, false) | (false, _, _) => {
                self.check_expr(rec, left, bind);
                self.check_expr(rec, right, bind);
            }
        }

        if overflows_int_literal(expr, arena)
            && !overflows_int_literal(left, arena)
            && !overflows_int_literal(right, arena)
        {
            self.report_int_overflow(expr);
        }

        self.reject_constant_integer_fault(rec, op, left, right, range, bind);

        if self.reject_reference_equality(rec, op, left, right, range, bind) {
            return;
        }
        if let Some(resolved) = self.check_binary_capability(rec, op, left, right, range, bind) {
            self.record_operator_type_args(rec, expr.index(), &resolved, bind);
            rec.desugar
                .operator_calls
                .insert(expr.index(), resolved.extension);
        } else {
            self.check_binary_operands(rec, op, left, right, range, bind);
        }
    }

    pub(super) fn check_compound(
        &mut self,
        rec: &mut Recorder,
        op: BinOp,
        target: ExprId,
        value: ExprId,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        self.reject_constant_integer_fault(rec, op, target, value, range, bind);
        let Some(resolved) = self.check_binary_capability(rec, op, target, value, range, bind)
        else {
            self.check_binary_operands(rec, op, target, value, range, bind);
            return;
        };
        self.record_operator_type_args(rec, value.index(), &resolved, bind);
        let ResolvedOperator {
            result, extension, ..
        } = resolved;
        rec.desugar
            .compound_operator_calls
            .insert(value.index(), extension);
        let place = self.assign_target_type(rec, target, bind);
        if !self.types_compatible_cached(&place, &result, Some(bind)) {
            let result_s = result.display(&self.ty_table, &bind.interner);
            let place_s = place.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::TypeMismatch,
                    format!("type mismatch: cannot assign '{result_s}' to '{place_s}'"),
                )
                .with_range(range),
            );
        }
    }
}
