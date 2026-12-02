use super::super::context::FnEmitter;
use vn_core::ast::{ExprId, ExprKind};
use vn_tir::{BackendTy, Resolution, Span, TirExpr, TirExprKind};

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
                let nn = inner.ty.non_nullable(self.tt);
                if inner.ty == nn {
                    return Some(inner);
                }
                let inner = self.pin(inner);
                self.pending.push(vn_tir::TirStmt::Expr(TirExpr {
                    kind: TirExprKind::Unary {
                        op: vn_tir::TirUnOp::Present,
                        operand: Box::new(inner.clone()),
                    },
                    ty: inner.ty,
                    res: Resolution::None,
                    span,
                }));
                Some(TirExpr {
                    kind: TirExprKind::Cast {
                        operand: Box::new(inner),
                    },
                    ty: nn,
                    res: Resolution::None,
                    span,
                })
            }

            ExprKind::As { expression, .. } => Some(self.lower_as_cast(*expression, ty, span)),

            ExprKind::Satisfies { expression, .. } => Some(self.lower_expr(*expression)),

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
            | ExprKind::Tuple { .. }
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
            | ExprKind::ClassExpr { .. }
            | ExprKind::Match { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => None,
        }
    }
}
