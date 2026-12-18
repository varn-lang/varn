use super::super::context::FnEmitter;
use vn_core::ast::{ExprId, ExprKind};
use vn_tir::{BackendTy, Span, TirExpr};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_expr_cast(
        &mut self,
        e: ExprId,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        match &self.ast_arena.expr(e).kind {
            ExprKind::NonNull { expression } => {
                let inner = self.lower_expr(*expression);
                Some(self.require_present(inner, span))
            }

            ExprKind::As {
                expression,
                type_ann,
            } => {
                let bare = matches!(type_ann.kind, vn_core::TypeKind::Named(..));
                Some(self.lower_as_cast(*expression, ty, bare, span))
            }

            ExprKind::Is {
                expression,
                type_ann,
            } => Some(self.lower_is(*expression, type_ann, span)),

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
            | ExprKind::Try { .. }
            | ExprKind::Match { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => None,
        }
    }
}
