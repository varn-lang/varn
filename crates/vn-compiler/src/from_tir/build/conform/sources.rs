use super::*;

impl<'m> Builder<'m> {
    pub(in super::super) fn running_function(&self) -> Option<&'m vn_tir::TirFunction> {
        let id = match self.inlining.last() {
            Some(frame) => Some(frame.func),
            None => self.self_fn,
        };
        self.tir.function(id?)
    }

    pub(super) fn describer(&self) -> Describer<'m> {
        let mut describer = Describer::within(self.tir, self.receiver_class());
        describer.function = self
            .running_function()
            .filter(|function| function.type_args_param.is_some())
            .map(|function| Arc::from(vn_tir::package::declared_name(&function.name)));
        if let Some(function) = self
            .running_function()
            .filter(|function| !function.type_scopes.is_empty())
        {
            describer.scopes = function.type_scopes.clone();
        }
        describer.untokened = self
            .running_function()
            .filter(|function| {
                function.type_args_param.is_none() && function.type_scopes.is_empty()
            })
            .map(|function| Arc::from(vn_tir::package::declared_name(&function.name)));
        describer
    }

    pub(super) fn type_sources(&mut self, describer: &Describer<'_>) -> Result<Option<[Value; 2]>> {
        if !describer.uses_receiver && !describer.uses_type_args {
            return Ok(None);
        }
        let receiver = if describer.uses_receiver {
            self.this_value()
        } else {
            self.null_value()
        };
        let chain: Vec<vn_tir::Resolution> = match self.running_function() {
            Some(function) if describer.uses_type_args => function
                .type_args_param
                .map(vn_tir::Resolution::Param)
                .into_iter()
                .chain(
                    function
                        .type_captures
                        .iter()
                        .copied()
                        .map(vn_tir::Resolution::Upvalue),
                )
                .collect(),
            Some(_) | None => Vec::new(),
        };
        let mut token = None;
        for res in chain.into_iter().rev() {
            let own = self.lower_expr(&vn_tir::TirExpr {
                kind: TirExprKind::Var,
                ty: BackendTy::Dynamic(DynReason::Boxed),
                res,
                span: vn_tir::Span::EMPTY,
            })?;
            token = Some(match token {
                None => own,
                Some(outer) => self.emit(
                    SsaOp::CallNativeOp {
                        object: outer,
                        args: vec![own],
                        op_id: vn_core::runtime_ops::RuntimeOp::MergeTypeArgs.id(),
                    },
                    BackendTy::Dynamic(DynReason::Boxed),
                ),
            });
        }
        let token = match token {
            Some(token) => token,
            None => self.null_value(),
        };
        Ok(Some([receiver, token]))
    }

    pub(super) fn null_value(&mut self) -> Value {
        self.emit(SsaOp::ConstNull, BackendTy::Dynamic(DynReason::Boxed))
    }

    pub(super) fn call_typed_op(
        &mut self,
        v: Value,
        ahead: &[Value],
        desc: &TypeDesc,
        leading: &[Value],
        ty: BackendTy,
        op_id: u64,
    ) -> Value {
        let text = self.emit(SsaOp::ConstStr(Arc::from(desc.encode())), BackendTy::Str);
        let mut args = ahead.to_vec();
        args.push(text);
        args.extend_from_slice(leading);
        let checked = self.emit(
            SsaOp::CallNativeOp {
                object: v,
                args,
                op_id,
            },
            BackendTy::Dynamic(DynReason::Boxed),
        );
        self.emit(SsaOp::Cast { operand: checked }, ty)
    }

    pub(super) fn this_value(&mut self) -> Value {
        match self.inlining.last().and_then(|frame| frame.this) {
            Some(this) => this,
            None => self.emit(SsaOp::This, BackendTy::Dynamic(DynReason::Runtime)),
        }
    }

    pub(super) fn receiver_class(&self) -> Option<Arc<str>> {
        match self.inlining.last() {
            Some(frame) => frame
                .this
                .and_then(|_| owner_of(self.tir, |func| func == frame.func)),
            None => self.member_of.clone(),
        }
    }
}
