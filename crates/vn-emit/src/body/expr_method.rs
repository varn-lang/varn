use super::call_contract::Callee;
use super::context::FnEmitter;
use super::small_utils::int_lit;
use std::sync::Arc;
use vn_core::ast::{AstId, ExprId};
use vn_tir::{BackendTy, DynReason, Resolution, Span, TirArg, TirExpr, TirExprKind, TirUnOp};

impl<'a> FnEmitter<'a> {
    fn enum_from_raw(&mut self, recv: &TirExpr, raw: TirExpr, span: Span) -> Option<TirExpr> {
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
        let result_ty = BackendTy::Nullable(self.tt.intern(recv.ty));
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
                ty: recv.ty,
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

    pub(super) fn member_call(
        &mut self,
        recv: TirExpr,
        name: Arc<str>,
        targs: Vec<TirArg>,
        ty: BackendTy,
        checked: Option<vn_tir::SigId>,
        call: Option<AstId>,
        span: Span,
    ) -> TirExpr {
        if name.as_ref() == vn_core::MemberKey::From.name()
            && let [TirArg::Expr(raw)] = targs.as_slice()
            && let Some(lowered) = self.enum_from_raw(&recv, raw.clone(), span)
        {
            return lowered;
        }
        let spreadable = targs
            .iter()
            .all(|a| matches!(a, TirArg::Expr(_) | TirArg::Spread(_)));

        if spreadable
            && let Some(cls) = self.core_class_name(recv.ty)
            && let Some(&op_id) = self.m.core_ops.get(&(Arc::from(cls), Arc::clone(&name)))
        {
            return TirExpr {
                kind: TirExprKind::MethodCall {
                    recv: Box::new(recv),
                    name,
                    args: targs,
                },
                ty,
                res: Resolution::NativeOp(op_id),
                span,
            };
        }

        if matches!(targs.first(), Some(TirArg::Expr(_)))
            && spreadable
            && let Some(op_id) =
                self.core_static_op(&recv, &name, crate::module_globals::CoreStaticKind::Method)
        {
            let mut operands = targs.into_iter();
            let head = match operands.next() {
                Some(TirArg::Expr(first)) => first,
                Some(TirArg::Spread(_)) | Some(TirArg::Named { .. }) | None => TirExpr {
                    kind: TirExprKind::NullLit,
                    ty: BackendTy::Dynamic(DynReason::Boxed),
                    res: Resolution::None,
                    span,
                },
            };
            return TirExpr {
                kind: TirExprKind::MethodCall {
                    recv: Box::new(head),
                    name,
                    args: operands.collect(),
                },
                ty,
                res: Resolution::NativeOp(op_id),
                span,
            };
        }

        self.method_call(recv, name, targs, ty, checked, call, span)
    }

    pub(super) fn method_resolution(
        &self,
        recv_ty: BackendTy,
        name: &Arc<str>,
        arg_count: usize,
        all_positional: bool,
        spread_static: bool,
    ) -> Resolution {
        let slotted = match recv_ty.non_nullable(self.tt) {
            BackendTy::Enum(id, _) => self.m.enums.get(id.0 as usize).and_then(|info| {
                let slot = info.member_slot(name)?;
                Some((slot, info.member_at(slot)?.sig))
            }),
            BackendTy::Class(..) => self.class_of(recv_ty).and_then(|ci| {
                let slot = ci.method_slot(name)?;
                Some((slot, ci.method_at(slot)?.sig))
            }),
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Fn(_)
            | BackendTy::Record(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => None,
        };
        if let Some((slot, sig)) = slotted {
            if !all_positional {
                if spread_static {
                    return Resolution::VtableSlot(slot);
                }
                return Resolution::ByName {
                    name: name.clone(),
                    why: DynReason::Spread,
                };
            }
            if self.tt.signature(sig).is_some_and(|sig| {
                sig.params.len() == arg_count || (sig.has_rest && arg_count + 1 >= sig.params.len())
            }) {
                return Resolution::VtableSlot(slot);
            }
        }
        if let Some(field) = self.class_of(recv_ty).and_then(|ci| ci.field(name)) {
            return Resolution::FieldSlot(field.slot);
        }
        self.by_name(name.clone(), recv_ty)
    }

    fn hands_type_args(&self, res: &Resolution, recv: BackendTy, call: Option<AstId>) -> bool {
        if let Resolution::VtableSlot(slot) = res {
            if let BackendTy::Enum(id, _) = recv.non_nullable(self.tt) {
                return self
                    .m
                    .enums
                    .get(id.0 as usize)
                    .and_then(|info| info.member_at(*slot))
                    .is_some_and(|method| method.takes_type_args);
            }
            return self
                .class_of(recv)
                .and_then(|ci| ci.method_at(*slot))
                .is_some_and(|method| method.takes_type_args);
        }
        self.core_class_name(recv).is_none()
            && call.is_some_and(|call| self.m.desugar.typed_calls.contains(&call))
    }

    pub(super) fn static_call(
        &mut self,
        recv: TirExpr,
        name: Arc<str>,
        targs: Vec<TirArg>,
        ty: BackendTy,
        checked: Option<vn_tir::SigId>,
        slot: u16,
        call: Option<AstId>,
        span: Span,
    ) -> TirExpr {
        let ci = self.class_ref_of(&recv).or_else(|| {
            if let BackendTy::ClassObject(instance) = recv.ty.non_nullable(self.tt) {
                self.class_of(self.tt.get(instance))
            } else {
                None
            }
        });
        let info = ci
            .and_then(|ci| ci.static_at(slot))
            .or_else(|| self.enum_ref_of(&recv).and_then(|ei| ei.static_at(slot)));
        let (sig, declared, typed) = info
            .map(|s| (checked.or(s.sig), s.ty, s.takes_type_args))
            .unwrap_or((checked, ty, false));
        let callee = TirExpr {
            kind: TirExprKind::Field {
                object: Box::new(recv),
                name: name.clone(),
            },
            ty: declared,
            res: Resolution::StaticField(slot),
            span,
        };
        let targs = self.fill_omitted(targs, None, sig);
        let (target, mut targs) = self.settle_args(None, Callee::Value(callee), targs, sig, span);
        if typed && targs.iter().all(|a| matches!(a, TirArg::Expr(_))) {
            self.push_type_args(&mut targs, call, sig);
        }
        TirExpr {
            kind: TirExprKind::Call {
                callee: Box::new(target.into_expr()),
                args: targs,
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn method_call(
        &mut self,
        recv: TirExpr,
        name: Arc<str>,
        targs: Vec<TirArg>,
        ty: BackendTy,
        checked: Option<vn_tir::SigId>,
        call: Option<AstId>,
        span: Span,
    ) -> TirExpr {
        if let Some(ci) = self.class_ref_of(&recv)
            && let Some(slot) = ci.static_slot(&name)
        {
            return self.static_call(recv, name, targs, ty, checked, slot, call, span);
        }
        if let BackendTy::ClassObject(instance) = recv.ty.non_nullable(self.tt)
            && let Some(ci) = self.class_of(self.tt.get(instance))
            && let Some(slot) = ci.static_slot(&name)
        {
            return self.static_call(recv, name, targs, ty, checked, slot, call, span);
        }
        if let Some(ei) = self.enum_ref_of(&recv)
            && let Some(slot) = ei.static_slot(&name)
        {
            return self.static_call(recv, name, targs, ty, checked, slot, call, span);
        }
        let class = self.class_of(recv.ty);
        let table_sig = class.and_then(|ci| {
            let slot = ci.method_slot(&name)?;
            Some(ci.method_at(slot)?.sig)
        });
        let method_sig = checked.filter(|_| class.is_some()).or(table_sig);
        let (recv, targs) = if self.core_class_name(recv.ty).is_some() {
            (recv, self.guard_args(None, targs, method_sig))
        } else {
            let targs = self.fill_omitted(targs, None, method_sig);
            let target = Callee::Method {
                recv,
                name: name.clone(),
            };
            let (target, targs) = self.settle_args(None, target, targs, method_sig, span);
            (target.into_expr(), targs)
        };
        let all_positional = targs.iter().all(|a| matches!(a, TirArg::Expr(_)));
        let spread_static = targs.iter().any(TirArg::is_spread)
            && targs.iter().all(|a| !matches!(a, TirArg::Named { .. }));
        let res =
            self.method_resolution(recv.ty, &name, targs.len(), all_positional, spread_static);
        let mut targs = targs;
        if all_positional && self.hands_type_args(&res, recv.ty, call) {
            self.push_type_args(&mut targs, call, method_sig.or(checked));
        }

        TirExpr {
            kind: TirExprKind::MethodCall {
                recv: Box::new(recv),
                name,
                args: targs,
            },
            ty,
            res,
            span,
        }
    }

    pub(super) fn lower_operator_call(
        &mut self,
        method: vn_core::capability::OperatorMethod,
        extension: Option<Arc<str>>,
        recv: ExprId,
        arg: Option<ExprId>,
        ty: BackendTy,
        span: Span,
        key: AstId,
    ) -> TirExpr {
        let recv = self.lower_expr(recv);
        let arg = arg.map(|a| self.lower_expr(a));
        self.operator_call(method, extension, recv, arg, ty, span, Some(key))
    }

    pub(super) fn operator_call(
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

    fn operator_member(
        &mut self,
        extension: Option<Arc<str>>,
        recv: TirExpr,
        name: Arc<str>,
        args: Vec<TirArg>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        match extension {
            Some(func) => TirExpr {
                kind: TirExprKind::ExtensionCall {
                    func,
                    recv: Box::new(recv),
                    args,
                },
                ty,
                res: Resolution::None,
                span,
            },
            None => self.method_call(recv, name, args, ty, None, None, span),
        }
    }
}
