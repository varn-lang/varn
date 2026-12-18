use super::super::context::FnEmitter;
use vn_core::ast::{ExprId, ExprKind};
use vn_tir::{BackendTy, Span, TirExpr};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_expr_ops(
        &mut self,
        e: ExprId,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        match &self.ast_arena.expr(e).kind {
            ExprKind::Binary { op, left, right } => {
                if let Some(extension) = self.m.desugar.operator_calls.get(&e.index()).cloned()
                    && let Some(method) = vn_core::capability::binary_operator_method(*op)
                {
                    return Some(self.lower_operator_call(
                        method,
                        extension,
                        *left,
                        Some(*right),
                        ty,
                        span,
                        e.index(),
                    ));
                }
                Some(self.lower_binary(*op, *left, *right, ty, span))
            }

            ExprKind::Unary {
                op,
                operand,
                prefix: _,
            } => {
                if let Some(extension) = self.m.desugar.operator_calls.get(&e.index()).cloned()
                    && let Some(method) = vn_core::capability::unary_operator_method(*op)
                {
                    return Some(self.lower_operator_call(
                        method,
                        extension,
                        *operand,
                        None,
                        ty,
                        span,
                        e.index(),
                    ));
                }
                Some(self.lower_unary(*op, *operand, ty, span))
            }

            ExprKind::Logical { op, left, right } => {
                Some(self.lower_logical(*op, *left, *right, ty, span))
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
            | ExprKind::Update { .. }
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
        }
    }
}
