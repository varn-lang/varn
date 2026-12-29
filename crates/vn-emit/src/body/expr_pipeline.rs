use super::call_contract::Callee;
use super::context::FnEmitter;
use vn_core::ast::{Arg, AstId, ExprId, ExprKind};
use vn_tir::{BackendTy, Resolution, Span, TirArg, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_pipeline(
        &mut self,
        left: ExprId,
        right: ExprId,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        if let ExprKind::Call { callee, args, .. } = &self.ast_arena.expr(right).kind {
            let (callee, args) = (*callee, args);
            let interner = self.m.interner;
            let has_placeholder = args.iter().any(|a| {
                matches!(
                    a,
                    Arg::Positional(e) | Arg::Named { value: e, .. }
                        if matches!(&self.ast_arena.expr(*e).kind, ExprKind::Identifier { name } if interner.resolve(*name) == vn_core::TokenKind::Placeholder.as_str())
                )
            });
            if has_placeholder {
                let lv = self.lower_expr(left);
                let piped = self.hoist(lv);
                let c = self.lower_callee(callee);
                let targs: Vec<TirArg> = args
                    .iter()
                    .map(|a| match a {
                        Arg::Positional(e)
                        | Arg::Named { value: e, .. }
                            if matches!(&self.ast_arena.expr(*e).kind, ExprKind::Identifier { name } if interner.resolve(*name) == vn_core::TokenKind::Placeholder.as_str()) =>
                        {
                            TirArg::Expr(piped.clone())
                        }
                        other @ Arg::Positional(_) | other @ Arg::Spread(_) | other @ Arg::Named { .. } => self.lower_arg(other),
                    })
                    .collect();
                let callee_sig = self.callee_signature(callee);
                let targs = if self.m.desugar.typed_calls.contains(&right.index()) {
                    self.pass_type_args(targs, right.index(), callee_sig, true)
                } else {
                    targs
                };
                return TirExpr {
                    kind: TirExprKind::Call {
                        callee: Box::new(c),
                        args: targs,
                    },
                    ty,
                    res: Resolution::None,
                    span,
                };
            }
        }
        let arg = self.lower_expr(left);
        let callee = self.lower_expr(right);
        TirExpr {
            kind: TirExprKind::Call {
                callee: Box::new(callee),
                args: vec![TirArg::Expr(arg)],
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn by_name_call(
        &mut self,
        call_id: AstId,
        callee: ExprId,
        args: &[Arg],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let c = self.lower_callee(callee);
        let targs = self.lower_call_args(call_id, args);
        self.call_value(call_id, callee, c, targs, ty, span)
    }

    pub(super) fn call_value(
        &mut self,
        call_id: AstId,
        callee: ExprId,
        c: TirExpr,
        targs: Vec<TirArg>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let callee_sig = self.callee_signature(callee);
        let (target, targs) =
            self.settle_args(Some(call_id), Callee::Value(c), targs, callee_sig, span);
        let c = target.into_expr();
        let targs = if self.m.desugar.typed_calls.contains(&call_id) {
            let positional = targs.iter().all(|a| matches!(a, TirArg::Expr(_)));
            self.pass_type_args(targs, call_id, callee_sig, positional)
        } else {
            targs
        };
        TirExpr {
            kind: TirExprKind::Call {
                callee: Box::new(c),
                args: targs,
            },
            ty,
            res: Resolution::None,
            span,
        }
    }
}
