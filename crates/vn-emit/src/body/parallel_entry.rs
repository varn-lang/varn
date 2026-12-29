use super::FnEmitter;
use std::sync::Arc;
use vn_tir::{
    BackendTy, Resolution, SigId, Span, TirArg, TirArrayEl, TirExpr, TirExprKind, TirStmt,
};

impl FnEmitter<'_> {
    pub(crate) fn parallel_entry_guard(
        &mut self,
        name: &str,
        sig: SigId,
        param_tys: &[BackendTy],
        return_ty: BackendTy,
    ) -> Option<TirStmt> {
        let slot = *self.m.globals.get(name)?;
        let BackendTy::Task(result) = return_ty else {
            return None;
        };
        let result = self.tt.get(result);
        let span = Span::EMPTY;
        let value = |kind, ty, res| TirExpr {
            kind,
            ty,
            res,
            span,
        };
        let operation = |op: vn_core::runtime_ops::RuntimeOp, recv, args, ty| {
            value(
                TirExprKind::MethodCall {
                    recv: Box::new(recv),
                    name: Arc::from(op.name()),
                    args,
                },
                ty,
                Resolution::NativeOp(op.id()),
            )
        };
        let entry = operation(
            vn_core::runtime_ops::RuntimeOp::ParallelEntry,
            value(TirExprKind::NullLit, crate::ty::NULL_TY, Resolution::None),
            Vec::new(),
            BackendTy::Bool,
        );
        let function = value(
            TirExprKind::Var,
            BackendTy::Fn(sig),
            Resolution::GlobalSlot(slot),
        );
        let arguments = param_tys
            .iter()
            .enumerate()
            .map(|(index, ty)| {
                TirArrayEl::Expr(value(
                    TirExprKind::Var,
                    *ty,
                    Resolution::Param(index as u32),
                ))
            })
            .collect();
        let list_ty = BackendTy::Array(
            self.tt
                .intern(BackendTy::Dynamic(vn_tir::DynReason::Declared)),
            vn_tir::Elements::Exact,
        );
        let list = value(TirExprKind::ArrayLit(arguments), list_ty, Resolution::None);
        let delegated = operation(
            vn_core::runtime_ops::RuntimeOp::Parallel,
            function,
            vec![TirArg::Expr(list)],
            return_ty,
        );
        let awaited = value(
            TirExprKind::Await {
                future: Box::new(delegated),
            },
            result,
            Resolution::None,
        );
        Some(TirStmt::If {
            cond: entry,
            then_body: Vec::new(),
            else_body: vec![TirStmt::Return(Some(awaited))],
        })
    }
}
