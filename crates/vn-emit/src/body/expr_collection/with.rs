use super::*;

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_value_with(
        &mut self,
        class: vn_tir::ClassId,
        object: ExprId,
        properties: &[ObjectProp],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let source = self.lower_expr(object);
        let source = self.pin(source);
        let mut given: Vec<(Arc<str>, TirExpr)> = Vec::new();
        for p in properties {
            if let ObjectProp::Property { key, value, .. } = p
                && let Some(name) = prop_key_name(key)
            {
                given.push((name, self.lower_expr(*value)));
            }
        }
        self.value_with_given(class, source, given, ty, span)
    }

    pub(in super::super) fn value_with_given(
        &mut self,
        class: vn_tir::ClassId,
        source: TirExpr,
        mut given: Vec<(Arc<str>, TirExpr)>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let fields: Vec<(Arc<str>, BackendTy)> = self.m.classes[class.0 as usize]
            .fields
            .iter()
            .map(|f| (f.name.clone(), f.ty))
            .collect();
        let args = fields
            .into_iter()
            .map(|(name, field_ty)| {
                let value = match given.iter().position(|(given_name, _)| *given_name == name) {
                    Some(at) => given.swap_remove(at).1,
                    None => self.field_access(source.clone(), name, field_ty, span),
                };
                TirArg::Expr(self.held_as(value, field_ty))
            })
            .collect();
        self.m.constructed.borrow_mut().insert(class.0);
        TirExpr {
            kind: TirExprKind::New {
                class,
                type_args: self.class_type_args(ty),
                args,
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(in super::super) fn lower_with(
        &mut self,
        object: ExprId,
        properties: &[ObjectProp],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        if let BackendTy::Class(class, _) = ty.non_nullable(self.tt)
            && self
                .m
                .classes
                .get(class.0 as usize)
                .is_some_and(|info| info.layout.is_value)
        {
            return self.lower_value_with(class, object, properties, ty, span);
        }
        let source = self.lower_expr(object);
        let mut given: Vec<(Arc<str>, TirExpr)> = Vec::new();
        for p in properties {
            if let ObjectProp::Property { key, value, .. } = p
                && let Some(name) = prop_key_name(key)
            {
                given.push((name, self.lower_expr(*value)));
            }
        }
        self.copy_with(source, given, ty, span)
    }

    pub(in super::super) fn copy_with(
        &mut self,
        source: TirExpr,
        given: Vec<(Arc<str>, TirExpr)>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let copy = self.fresh_local(ty);
        let copy_var = TirExpr {
            kind: TirExprKind::Var,
            ty,
            res: Resolution::Local(copy),
            span,
        };
        let duplicate = TirExpr {
            kind: TirExprKind::MethodCall {
                recv: Box::new(source),
                name: Arc::from(vn_core::runtime_ops::RuntimeOp::Copy.name()),
                args: Vec::new(),
            },
            ty,
            res: Resolution::NativeOp(vn_core::runtime_ops::RuntimeOp::Copy.id()),
            span,
        };
        let mut stmts = vec![TirStmt::Let {
            local: copy,
            ty,
            init: Some(duplicate),
        }];
        for (name, value) in given {
            let field_ty = self
                .class_of(ty)
                .and_then(|ci| ci.field(&name))
                .map_or(value.ty, |field| field.ty);
            let target = self.field_place(copy_var.clone(), name, field_ty, span);
            stmts.push(TirStmt::Expr(TirExpr {
                kind: TirExprKind::Assign {
                    target: Box::new(target),
                    value: Box::new(value),
                },
                ty: field_ty,
                res: Resolution::None,
                span,
            }));
        }
        TirExpr {
            kind: TirExprKind::Seq {
                stmts,
                value: Box::new(copy_var),
            },
            ty,
            res: Resolution::None,
            span,
        }
    }
}
