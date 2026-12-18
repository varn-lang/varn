use super::context::FnEmitter;
use rustc_hash::FxHashSet;
use std::sync::Arc;
use vn_tir::{BackendTy, Resolution, Span, TirArg, TirExpr, TirExprKind, TirFunction, TirStmt};

impl<'a> FnEmitter<'a> {
    pub(super) fn bind_core_method(
        &mut self,
        receiver: TirExpr,
        name: Arc<str>,
        op_id: u64,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        let BackendTy::Fn(sig_id) = ty else {
            return None;
        };
        let sig = self.tt.signature(sig_id)?.clone();
        let receiver_ty = receiver.ty;
        let func_id = vn_tir::FnId(self.closure_base + self.out_closures.len() as u32);
        let slot = self.out_closures.len();
        self.out_closures.push(TirFunction {
            name: Arc::from(vn_core::well_known::CLOSURE_NAME),
            sig: sig_id,
            params: Vec::new(),
            return_ty: BackendTy::Void,
            locals: Vec::new(),
            bindings: Vec::new(),
            body: Vec::new(),
            has_this: false,
            this_class: None,
            is_async: false,
            is_generator: false,
            has_rest: sig.has_rest,
            force_inline: false,
            type_args_param: None,
            type_captures: Vec::new(),
            type_scopes: Vec::new(),
        });

        let local = self.bind_local(Arc::from(vn_core::well_known::BOUND_RECEIVER), receiver_ty);
        self.pending.push(TirStmt::Let {
            local,
            ty: receiver_ty,
            init: Some(receiver),
        });
        self.captured_locals.insert(local.0);

        let param_names: Vec<Arc<str>> = (0..sig.params.len())
            .map(|i| Arc::from(vn_core::well_known::bound_param_name(i)))
            .collect();
        let mut sub = FnEmitter::new(
            self.ast_arena,
            self.expr_table,
            &mut *self.tt,
            self.m,
            &mut *self.out_closures,
            self.closure_base,
            param_names,
        );
        let mut outer: FxHashSet<Arc<str>> = FxHashSet::default();
        outer.insert(Arc::from(vn_core::well_known::BOUND_RECEIVER));
        sub.outer_names = outer;
        sub.expect_results(sig.return_ty, false, false);
        let inner_receiver = TirExpr {
            kind: TirExprKind::Var,
            ty: receiver_ty,
            res: sub.resolve_name(vn_core::well_known::BOUND_RECEIVER),
            span,
        };
        let last = sig.params.len().saturating_sub(1);
        let args: Vec<TirArg> = sig
            .params
            .iter()
            .enumerate()
            .map(|(i, &param_ty)| {
                let value = TirExpr {
                    kind: TirExprKind::Var,
                    ty: param_ty,
                    res: Resolution::Param(i as u32),
                    span,
                };
                if sig.has_rest && i == last {
                    TirArg::Spread(value)
                } else {
                    TirArg::Expr(value)
                }
            })
            .collect();
        let call = TirExpr {
            kind: TirExprKind::MethodCall {
                recv: Box::new(inner_receiver),
                name,
                args,
            },
            ty: sig.return_ty,
            res: Resolution::NativeOp(op_id),
            span,
        };
        let mut body = std::mem::take(&mut sub.pending);
        body.push(TirStmt::Return(Some(call)));
        let (locals, bindings) = sub.take_frame();
        let captures = std::mem::take(&mut sub.captures);
        self.out_closures[slot] = TirFunction {
            name: Arc::from(vn_core::well_known::CLOSURE_NAME),
            sig: sig_id,
            params: sig.params.clone(),
            return_ty: sig.return_ty,
            locals,
            bindings,
            body,
            has_this: false,
            this_class: None,
            is_async: false,
            is_generator: false,
            has_rest: sig.has_rest,
            force_inline: false,
            type_args_param: None,
            type_captures: Vec::new(),
            type_scopes: Vec::new(),
        };
        let upvalues = captures
            .iter()
            .map(|_| vn_tir::TirUpvalue::ParentLocal(local.0))
            .collect();
        Some(TirExpr {
            kind: TirExprKind::Closure {
                func: func_id,
                upvalues,
            },
            ty,
            res: Resolution::None,
            span,
        })
    }
}
