use super::FnEmitter;
use std::sync::Arc;
use vn_tir::{BackendTy, DynReason, Resolution, Span, TirArg, TirArrayEl, TirExpr, TirExprKind};

impl FnEmitter<'_> {
    pub(super) fn parallel_call(
        &mut self,
        function: TirExpr,
        args: Vec<TirArg>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let elements = args
            .into_iter()
            .filter_map(|arg| match arg {
                TirArg::Expr(value) => Some(TirArrayEl::Expr(value)),
                TirArg::Spread(_) | TirArg::Named { .. } => None,
            })
            .collect();
        let list_ty = BackendTy::Array(self.tt.intern(BackendTy::Dynamic(DynReason::Declared)));
        let list = TirExpr {
            kind: TirExprKind::ArrayLit(elements),
            ty: list_ty,
            res: Resolution::None,
            span,
        };
        TirExpr {
            kind: TirExprKind::MethodCall {
                recv: Box::new(function),
                name: Arc::from(vn_core::runtime_ops::RuntimeOp::Parallel.name()),
                args: vec![TirArg::Expr(list)],
            },
            ty,
            res: Resolution::NativeOp(vn_core::runtime_ops::RuntimeOp::Parallel.id()),
            span,
        }
    }
}
