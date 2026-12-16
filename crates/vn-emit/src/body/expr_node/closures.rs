use super::super::context::FnEmitter;
use super::super::expr_closure::ClosureBody;
use vn_core::ast::{ExprId, ExprKind};
use vn_tir::{BackendTy, Span, TirExpr};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_expr_closure(
        &mut self,
        e: ExprId,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        match &self.ast_arena.expr(e).kind {
            ExprKind::Function {
                type_params,
                params,
                body,
                is_async,
                is_generator,
                ..
            } => {
                self.open_closure_params(e, type_params);
                let closure = self.lower_closure(
                    params,
                    ClosureBody::Stmt(*body),
                    *is_async,
                    *is_generator,
                    ty,
                    self.expr_table.get(&e.index()).map(|entry| entry.ty),
                    span,
                );
                self.tt.close_params();
                Some(closure)
            }

            ExprKind::Arrow {
                type_params,
                params,
                body,
                is_async,
                ..
            } => {
                let cb = match body.as_ref() {
                    vn_core::ast::ArrowBody::Expr(e) => ClosureBody::Expr(*e),
                    vn_core::ast::ArrowBody::Block(s) => ClosureBody::Stmt(*s),
                };
                let fn_ty = self.expr_table.get(&e.index()).map(|entry| entry.ty);
                self.open_closure_params(e, type_params);
                let closure = self.lower_closure(params, cb, *is_async, false, ty, fn_ty, span);
                self.tt.close_params();
                Some(closure)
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
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::New { .. }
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

    fn open_closure_params(&mut self, e: ExprId, type_params: &[vn_core::ast::TypeParam]) {
        let names = crate::functions::param_names_of(type_params, self.m.interner);
        self.tt
            .open_params(vn_tir::ParamOwner::Closure(e.index()), names);
        crate::functions::bound_params(self.tt, type_params, &self.m);
    }
}
