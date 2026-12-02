use super::super::context::FnEmitter;
use vn_core::ast::{ExprId, ExprKind};
use vn_tir::{BackendTy, Span, TirExpr};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_expr_call(
        &mut self,
        e: ExprId,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        match &self.ast_arena.expr(e).kind {
            ExprKind::Call {
                callee,
                args,
                optional,
                type_args: _,
            } => {
                let callee = *callee;
                let call = if *optional {
                    self.lower_optional_call(e.index(), callee, args, ty, span)
                } else {
                    self.lower_call(e.index(), callee, args, ty, span)
                };
                if !self.m.desugar.decoded_calls.contains(&e.index()) {
                    return Some(call);
                }
                let untrusted = TirExpr {
                    ty: BackendTy::Dynamic(vn_tir::DynReason::Generic),
                    ..call
                };
                Some(self.decode_dynamic(untrusted, ty))
            }

            ExprKind::New { callee, args, .. } => {
                let callee = *callee;
                Some(self.lower_new(e.index(), callee, args, ty, span))
            }

            ExprKind::TaggedTemplate { tag, template } => {
                Some(self.lower_tagged_template(*tag, *template, ty, span))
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
            | ExprKind::Satisfies { .. }
            | ExprKind::ClassExpr { .. }
            | ExprKind::Match { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => None,
        }
    }
}
