use super::*;

impl<'a> FnEmitter<'a> {
    pub(super) fn enum_from_raw(
        &mut self,
        recv: &TirExpr,
        raw: TirExpr,
        span: Span,
    ) -> Option<TirExpr> {
        let (id, info) = self.enum_object_of(recv)?;
        if info.member_slot(vn_core::MemberKey::From.name()).is_some()
            || info.static_slot(vn_core::MemberKey::From.name()).is_some()
            || info.variants.iter().any(|v| !v.payload.is_empty())
        {
            return None;
        }
        let variants: Vec<(Arc<str>, i64)> = info
            .variants
            .iter()
            .map(|v| (v.name.clone(), v.tag))
            .collect();
        let variant_ty = BackendTy::enumeration(id);
        let result_ty = BackendTy::Nullable(self.tt.intern(variant_ty));
        let raw = self.pin(raw);
        let mut chosen = TirExpr {
            kind: TirExprKind::NullLit,
            ty: result_ty,
            res: Resolution::None,
            span,
        };
        for (variant, tag) in variants.into_iter().rev() {
            let cond = TirExpr {
                kind: TirExprKind::Binary {
                    op: vn_core::BinOp::Eq,
                    lhs: Box::new(raw.clone()),
                    rhs: Box::new(int_lit(tag)),
                },
                ty: BackendTy::Bool,
                res: Resolution::None,
                span,
            };
            let value = TirExpr {
                kind: TirExprKind::Field {
                    object: Box::new(recv.clone()),
                    name: variant,
                },
                ty: variant_ty,
                res: Resolution::EnumVariant { enum_id: id, tag },
                span,
            };
            let value = self.cast_to(value, result_ty);
            chosen = TirExpr {
                kind: TirExprKind::Select {
                    cond: Box::new(cond),
                    then_val: Box::new(value),
                    else_val: Box::new(chosen),
                },
                ty: result_ty,
                res: Resolution::None,
                span,
            };
        }
        Some(chosen)
    }

    pub(in super::super) fn operator_call(
        &mut self,
        method: vn_core::capability::OperatorMethod,
        extension: Option<Arc<str>>,
        recv: TirExpr,
        arg: Option<TirExpr>,
        ty: BackendTy,
        span: Span,
        key: Option<AstId>,
    ) -> TirExpr {
        use vn_core::capability::OperatorShape;
        let mut args: Vec<TirArg> = arg.map(|a| vec![TirArg::Expr(a)]).unwrap_or_default();
        if extension.is_some()
            && let Some(received) = key
                .and_then(|key| self.m.desugar.operator_type_args.get(&key))
                .cloned()
        {
            args.push(TirArg::Expr(self.type_args_of_chosen(received)));
        }
        let name: Arc<str> = Arc::from(method.method);
        match method.shape {
            OperatorShape::Value => self.operator_member(extension, recv, name, args, ty, span),
            OperatorShape::Equals => {
                self.operator_member(extension, recv, name, args, BackendTy::Bool, span)
            }
            OperatorShape::NotEquals => {
                let equals =
                    self.operator_member(extension, recv, name, args, BackendTy::Bool, span);
                TirExpr {
                    kind: TirExprKind::Unary {
                        op: TirUnOp::Scalar(vn_core::UnOp::Not),
                        operand: Box::new(equals),
                    },
                    ty: BackendTy::Bool,
                    res: Resolution::None,
                    span,
                }
            }
            OperatorShape::CompareToZero(op) => {
                let compared =
                    self.operator_member(extension, recv, name, args, BackendTy::INT, span);
                TirExpr {
                    kind: TirExprKind::Binary {
                        op,
                        lhs: Box::new(compared),
                        rhs: Box::new(int_lit(0)),
                    },
                    ty: BackendTy::Bool,
                    res: Resolution::None,
                    span,
                }
            }
        }
    }
}
