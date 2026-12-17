use super::super::context::FnEmitter;
use super::super::expr_assign::AssignValue;
use super::super::small_utils::assign_bin_op;
use vn_core::ast::destructure::is_destructuring_assign;
use vn_core::ast::{ExprId, ExprKind};
use vn_tir::{BackendTy, Span, TirExpr};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_expr_assign(
        &mut self,
        e: ExprId,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        match &self.ast_arena.expr(e).kind {
            ExprKind::Assign { op, target, value }
                if is_destructuring_assign(self.ast_arena, *op, *target) =>
            {
                let (target, value) = (*target, *value);
                Some(self.lower_destructure_assign(target, value))
            }
            ExprKind::Assign { op, target, value }
                if matches!(assign_bin_op(*op), Ok(None))
                    && matches!(&self.ast_arena.expr(*target).kind, ExprKind::Member { .. })
                    && self
                        .m
                        .desugar
                        .extension_set_members
                        .contains_key(&self.ast_arena.expr(*target).range.start.offset) =>
            {
                let (target, value) = (*target, *value);
                Some(self.lower_extension_assign(target, AssignValue::Expr(value), ty, span))
            }
            ExprKind::Assign {
                op: vn_core::ast::operators::AssignOp::Assign,
                target,
                value,
            } if matches!(
                &self.ast_arena.expr(*target).kind,
                ExprKind::Identifier { name }
                    if self.m.interner.resolve(*name) == vn_core::TokenKind::Placeholder.as_str()
            ) =>
            {
                Some(self.lower_expr(*value))
            }
            ExprKind::Assign { op, target, value }
                if self.is_index_member(*target)
                    && !self.is_value_field_place(*target)
                    && matches!(
                        &self.ast_arena.expr(*target).kind,
                        ExprKind::Member {
                            optional: false,
                            ..
                        }
                    ) =>
            {
                let (op, target, value) = (*op, *target, *value);
                let ExprKind::Member {
                    object, property, ..
                } = &self.ast_arena.expr(target).kind
                else {
                    unreachable!()
                };
                let (object, property) = (*object, *property);
                Some(self.lower_index_assign(
                    op,
                    object,
                    property,
                    AssignValue::Expr(value),
                    ty,
                    span,
                ))
            }
            ExprKind::Assign { op, target, value }
                if matches!(
                    self.ast_arena.expr(*target).kind,
                    ExprKind::Identifier { .. } | ExprKind::Member { .. }
                ) =>
            {
                let (op, target, value) = (*op, *target, *value);
                Some(self.lower_plain_assign(op, target, AssignValue::Expr(value), ty, span))
            }

            ExprKind::Update {
                op,
                operand,
                prefix,
            } if self.is_index_member(*operand)
                && !self.is_value_field_place(*operand)
                && matches!(
                    &self.ast_arena.expr(*operand).kind,
                    ExprKind::Member {
                        optional: false,
                        ..
                    }
                ) =>
            {
                let (op, operand, prefix) = (*op, *operand, *prefix);
                let ExprKind::Member {
                    object, property, ..
                } = &self.ast_arena.expr(operand).kind
                else {
                    unreachable!()
                };
                let (object, property) = (*object, *property);
                Some(self.lower_index_update(op, object, property, prefix, ty, span))
            }

            ExprKind::Update {
                op,
                operand,
                prefix,
            } if matches!(
                self.ast_arena.expr(*operand).kind,
                ExprKind::Identifier { .. } | ExprKind::Member { .. }
            ) =>
            {
                let (op, operand, prefix) = (*op, *operand, *prefix);
                Some(self.lower_plain_update(op, operand, prefix, span))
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
            | ExprKind::Identifier { .. }
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::ImportMeta(_)
            | ExprKind::Array { .. }
            | ExprKind::Object { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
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
            | ExprKind::MetaAccess { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Update { .. } => None,
        }
    }
}
