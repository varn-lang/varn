use super::super::context::FnEmitter;
use std::sync::Arc;
use vn_core::ast::{ExprId, ExprKind};
use vn_tir::{BackendTy, DynReason, Resolution, Span, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_expr_meta(
        &mut self,
        e: ExprId,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        match &self.ast_arena.expr(e).kind {
            ExprKind::ImportMeta(property) => Some(match property.global_slot() {
                Some(slot) => TirExpr {
                    kind: TirExprKind::Var,
                    ty,
                    res: Resolution::GlobalSlot(slot),
                    span,
                },
                None => TirExpr {
                    kind: TirExprKind::StrLit(Arc::clone(&self.m.source_dir)),
                    ty,
                    res: Resolution::None,
                    span,
                },
            }),

            ExprKind::MetaAccess { target, property } => {
                let obj = self.lower_expr(*target);
                let Some(key) = vn_core::MetaKey::of(self.m.interner.resolve(*property)) else {
                    return Some(TirExpr {
                        kind: TirExprKind::NullLit,
                        ty,
                        res: Resolution::None,
                        span,
                    });
                };
                if key == vn_core::MetaKey::Type
                    && let Some(name) = self.static_type_name(obj.ty)
                {
                    let name = TirExpr {
                        kind: TirExprKind::StrLit(Arc::from(name)),
                        ty: BackendTy::Str,
                        res: Resolution::None,
                        span,
                    };
                    return Some(TirExpr {
                        kind: TirExprKind::Seq {
                            stmts: vec![vn_tir::TirStmt::Expr(obj)],
                            value: Box::new(name),
                        },
                        ty: BackendTy::Str,
                        res: Resolution::None,
                        span,
                    });
                }
                Some(TirExpr {
                    kind: TirExprKind::MethodCall {
                        recv: Box::new(obj),
                        name: Arc::from(key.name()),
                        args: vec![vn_tir::TirArg::Expr(TirExpr {
                            kind: TirExprKind::IntLit(key.index()),
                            ty: BackendTy::INT,
                            res: Resolution::None,
                            span,
                        })],
                    },
                    ty,
                    res: Resolution::NativeOp(vn_core::runtime_ops::RuntimeOp::Meta.id()),
                    span,
                })
            }

            ExprKind::Super => {
                let sty = self
                    .this_class
                    .map(BackendTy::Class)
                    .unwrap_or(BackendTy::Dynamic(DynReason::Unrecorded));
                Some(TirExpr {
                    kind: TirExprKind::Var,
                    ty: sty,
                    res: Resolution::None,
                    span,
                })
            }

            ExprKind::ClassExpr { .. } => Some(TirExpr {
                kind: TirExprKind::Var,
                ty,
                res: self.resolve_name("<anon>"),
                span,
            }),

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
            | ExprKind::NonNull { .. }
            | ExprKind::Try { .. }
            | ExprKind::As { .. }
            | ExprKind::Satisfies { .. }
            | ExprKind::Match { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. } => None,
        }
    }
}
