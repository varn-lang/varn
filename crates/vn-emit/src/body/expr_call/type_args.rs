use super::*;

impl<'a> FnEmitter<'a> {
    pub(in super::super) fn type_args_of_chosen(
        &mut self,
        chosen: Vec<vn_sem::types::Type>,
    ) -> TirExpr {
        let args = chosen
            .iter()
            .map(|ty| {
                crate::ty::lower_type(
                    ty,
                    self.m.checker_table,
                    self.m.interner,
                    self.tt,
                    self.m.names,
                )
            })
            .collect();
        TirExpr {
            kind: TirExprKind::TypeArgs(args),
            ty: BackendTy::Dynamic(vn_tir::DynReason::Boxed),
            res: Resolution::None,
            span: Span::EMPTY,
        }
    }

    pub(in super::super) fn pass_type_args(
        &mut self,
        targs: Vec<TirArg>,
        call_id: AstId,
        callee_sig: Option<vn_tir::SigId>,
        positional: bool,
    ) -> Vec<TirArg> {
        let Some((declared, has_rest)) = callee_sig
            .and_then(|sig| self.tt.signature(sig))
            .map(|sig| (sig.params.len(), sig.has_rest))
        else {
            return targs;
        };
        let mut targs = targs;
        if positional {
            targs = self.fill_omitted(targs, Some(call_id), callee_sig);
            self.pad_to(&mut targs, declared - usize::from(has_rest));
        }
        targs.push(TirArg::Expr(self.type_args_of(call_id)));
        targs
    }

    pub(in super::super) fn complete_known_call(
        &mut self,
        targs: Vec<TirArg>,
        call_id: AstId,
        callee_sig: Option<vn_tir::SigId>,
        (fn_id, arity): (u32, u32),
    ) -> Vec<TirArg> {
        let mut targs = self.fill_omitted(targs, Some(call_id), callee_sig);
        let typed = self.m.typed_fns.contains(&fn_id);
        let has_rest = callee_sig
            .and_then(|sig| self.tt.signature(sig))
            .is_some_and(|sig| sig.has_rest);
        let fixed = arity as usize - usize::from(has_rest);
        while targs.len() + usize::from(typed) < fixed {
            targs.push(TirArg::Expr(TirExpr {
                kind: TirExprKind::NullLit,
                ty: crate::ty::NULL_TY,
                res: Resolution::None,
                span: Span::EMPTY,
            }));
        }
        if typed {
            targs.push(TirArg::Expr(self.type_args_of(call_id)));
        }
        targs
    }
}
