use super::super::context::FnEmitter;
use vn_core::ast::{ExprId, ExprKind};
use vn_tir::{BackendTy, Span, TirExpr};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_expr_control(
        &mut self,
        e: ExprId,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        match &self.ast_arena.expr(e).kind {
            ExprKind::Match { subject, cases } => {
                let subject = *subject;
                Some(self.lower_match_expr(subject, cases, ty, span))
            }

            ExprKind::Conditional {
                test,
                consequent,
                alternate,
            } => {
                let (test, consequent, alternate) = (*test, *consequent, *alternate);
                Some(self.lower_conditional(test, consequent, alternate, ty, span))
            }

            ExprKind::Try { expression } => Some(self.lower_try_expr(*expression, ty, span)),

            ExprKind::Await { argument } => Some(self.lower_await(*argument, ty, span)),

            ExprKind::Yield { argument } => Some(self.lower_yield(*argument, span)),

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
            | ExprKind::Tuple { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::New { .. }
            | ExprKind::Function { .. }
            | ExprKind::Arrow { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Paren { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::As { .. }
            | ExprKind::Satisfies { .. }
            | ExprKind::ClassExpr { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => None,
        }
    }
}
