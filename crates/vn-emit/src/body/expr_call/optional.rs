use super::*;

impl<'a> FnEmitter<'a> {
    pub(in super::super) fn lower_optional_call(
        &mut self,
        call_id: AstId,
        callee: ExprId,
        args: &[Arg],
        span: Span,
    ) -> TirExpr {
        let value = self.lower_callee(callee);
        let value = self.pin(value);
        let is_null = TirExpr {
            kind: TirExprKind::Unary {
                op: TirUnOp::IsNull,
                operand: Box::new(value.clone()),
            },
            ty: BackendTy::Bool,
            res: Resolution::None,
            span,
        };
        let present = TirExpr {
            ty: value.ty.non_nullable(self.tt),
            ..value
        };
        let mark = self.pending.len();
        let targs = self.lower_call_args(call_id, args);
        let callee_sig = self.callee_signature(callee);
        let (target, targs) = self.settle_args(
            Some(call_id),
            Callee::Value(present),
            targs,
            callee_sig,
            span,
        );
        let call = TirExpr {
            kind: TirExprKind::Call {
                callee: Box::new(target.into_expr()),
                args: targs,
            },
            ty: self.chained_result(call_id),
            res: Resolution::None,
            span,
        };
        let call = self.sealed_since(mark, call);
        self.null_or(is_null, call, span)
    }

    pub(super) fn chained_result(&mut self, call_id: AstId) -> BackendTy {
        let (names, table, interner) = (self.m.names, self.m.checker_table, self.m.interner);
        let Some(own) = self.m.desugar.chained_results.get(&call_id) else {
            unreachable!("the checker records what every chained call returns")
        };
        crate::ty::lower_type(own, table, interner, self.tt, names)
    }
}
