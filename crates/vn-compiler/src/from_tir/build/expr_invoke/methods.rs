use super::super::inline_dispatch::Dispatch;
use super::*;
use vn_tir::inlinable::CallSite;

pub(super) fn map_entries(args: &[vn_tir::TirArg]) -> Option<Vec<(&TirExpr, &TirExpr)>> {
    use vn_tir::{TirArg, TirArrayEl, TirExprKind};
    if args.is_empty() {
        return Some(Vec::new());
    }
    let [TirArg::Expr(only)] = args else {
        return None;
    };
    let mut source = only;
    while let TirExprKind::Cast { operand } = &source.kind {
        source = operand;
    }
    if matches!(source.kind, TirExprKind::NullLit) {
        return Some(Vec::new());
    }
    let TirExprKind::ArrayLit(elements) = &source.kind else {
        return None;
    };
    elements
        .iter()
        .map(|element| {
            let TirArrayEl::Expr(entry) = element else {
                return None;
            };
            if let TirExprKind::TupleLit(pair) = &entry.kind
                && let [key, value] = pair.as_slice()
            {
                return Some((key, value));
            }
            if let TirExprKind::ArrayLit(pair) = &entry.kind
                && let [TirArrayEl::Expr(key), TirArrayEl::Expr(value)] = pair.as_slice()
            {
                return Some((key, value));
            }
            None
        })
        .collect()
}

impl<'m> Builder<'m> {
    pub(in super::super) fn lower_method_call(
        &mut self,
        recv: &TirExpr,
        name: &std::sync::Arc<str>,
        args: &[vn_tir::TirArg],
        res: &Resolution,
        ty: BackendTy,
    ) -> Result<Value> {
        let r = self.lower_expr(recv)?;
        if let Resolution::NativeOp(op_id) = res
            && args.iter().any(vn_tir::TirArg::is_spread)
        {
            let (spread_args, _) = self.lower_spreadable(args)?;
            let array = match spread_args.as_slice() {
                [only]
                    if only.spread && matches!(self.value_ty(only.value), BackendTy::Array(..)) =>
                {
                    only.value
                }
                _ => self.emit(
                    SsaOp::BuildArraySpread {
                        elements: spread_args,
                        storage: vn_core::ArrayStorage::Boxed,
                    },
                    BackendTy::Dynamic(DynReason::Boxed),
                ),
            };
            return Ok(self.emit(
                SsaOp::CallNativeSpread {
                    object: r,
                    array,
                    op_id: *op_id,
                },
                ty,
            ));
        }
        if args.iter().any(vn_tir::TirArg::is_spread) {
            let bound = match res {
                Resolution::VtableSlot(slot) => self.emit(
                    SsaOp::GetSlotMethod {
                        object: r,
                        slot: *slot,
                    },
                    BackendTy::Dynamic(DynReason::Runtime),
                ),
                Resolution::InterfaceMember(selector) => self.emit(
                    SsaOp::InterfaceGet {
                        object: r,
                        selector: *selector,
                    },
                    BackendTy::Dynamic(DynReason::Runtime),
                ),
                Resolution::None
                | Resolution::Local(_)
                | Resolution::Param(_)
                | Resolution::Upvalue(_)
                | Resolution::GlobalSlot(_)
                | Resolution::NativeGlobal(_)
                | Resolution::ModuleSlot { .. }
                | Resolution::FieldSlot(_)
                | Resolution::StaticField(_)
                | Resolution::RecordSlot(_)
                | Resolution::DirectFn(_)
                | Resolution::Intrinsic(_)
                | Resolution::NativeOp(_)
                | Resolution::NativeDecode { .. }
                | Resolution::EnumVariant { .. }
                | Resolution::ByName { .. } => self.emit(
                    SsaOp::GetProperty {
                        object: r,
                        name: name.clone(),
                    },
                    BackendTy::Dynamic(DynReason::Runtime),
                ),
            };
            return self.lower_call(bound, args, ty);
        }
        if !matches!(
            res,
            Resolution::NativeOp(_) | Resolution::NativeDecode { .. }
        ) && let Some(v) = self.try_inline_method_call(recv, r, name, args, ty)?
        {
            return Ok(v);
        }
        if let Resolution::VtableSlot(slot) = res {
            let dispatch = Dispatch::Slot(*slot);
            if let Some(plan) = self.dispatch_plan(dispatch, recv.ty, name, args, CallSite::Called)
            {
                return self.inline_dispatch(plan, r, ty, None);
            }
            let argv = self.lower_args(args)?;
            return Ok(self.emit(
                SsaOp::InvokeSlot {
                    recv: r,
                    slot: *slot,
                    args: argv,
                },
                ty,
            ));
        }
        if let Resolution::NativeOp(op_id) = res
            && let Some(v) = self.try_inline_hof(recv, r, *op_id, args, ty)?
        {
            return Ok(v);
        }
        if let Resolution::NativeOp(op_id) = res
            && let Some(v) = self.try_inline_array_sort(recv, r, *op_id, args)?
        {
            return Ok(v);
        }
        if let Resolution::InterfaceMember(selector) = res {
            let dispatch = Dispatch::Selector(*selector);
            if let Some(plan) = self.dispatch_plan(dispatch, recv.ty, name, args, CallSite::Called)
            {
                return self.inline_dispatch(plan, r, ty, None);
            }
            let argv = self.lower_tagged_args(args)?;
            return Ok(self.emit(
                SsaOp::InterfaceInvoke {
                    recv: r,
                    selector: *selector,
                    args: argv,
                },
                ty,
            ));
        }
        let argv = self.lower_args(args)?;
        if let Resolution::NativeOp(op_id) = res {
            if *op_id == vn_core::op_id::KnownOp::ArrayPush.id() && argv.len() == 1 {
                self.emit_effect(SsaOp::ArrayPush {
                    array: r,
                    value: argv[0],
                });
                return Ok(self.emit(SsaOp::ConstNull, ty));
            }
            return Ok(self.emit(
                SsaOp::CallNativeOp {
                    object: r,
                    args: argv,
                    op_id: *op_id,
                },
                ty,
            ));
        }
        Ok(self.emit(
            SsaOp::MethodCall {
                recv: r,
                name: name.clone(),
                args: argv,
            },
            ty,
        ))
    }

    pub(in super::super) fn lower_make_variant(
        &mut self,
        args: &[vn_tir::TirArg],
        res: &Resolution,
        ty: BackendTy,
    ) -> Result<Value> {
        let (enum_id, tag) = match res {
            Resolution::EnumVariant { enum_id, tag } => (*enum_id, *tag),
            Resolution::None
            | Resolution::Local(_)
            | Resolution::Param(_)
            | Resolution::Upvalue(_)
            | Resolution::GlobalSlot(_)
            | Resolution::NativeGlobal(_)
            | Resolution::ModuleSlot { .. }
            | Resolution::FieldSlot(_)
            | Resolution::StaticField(_)
            | Resolution::InterfaceMember(_)
            | Resolution::RecordSlot(_)
            | Resolution::VtableSlot(_)
            | Resolution::DirectFn(_)
            | Resolution::Intrinsic(_)
            | Resolution::NativeOp(_)
            | Resolution::NativeDecode { .. }
            | Resolution::ByName { .. } => {
                return Err(OptError::Unsupported("from_tir: MakeVariant without res"))
            }
        };
        let ei = self
            .tir
            .enum_info(enum_id)
            .ok_or(OptError::Unsupported("from_tir: enum out of range"))?;
        let shared = ei.fields.len() as u16;
        let (vname, fields) = ei
            .variant_at(tag)
            .map(|v| (v.name.clone(), v.payload.len()))
            .ok_or(OptError::Unsupported("from_tir: variant out of range"))?;
        let slot = self
            .gslot(&vn_tir::variant_global(enum_id, &vname))
            .ok_or(OptError::Unsupported("from_tir: variant without a slot"))?;
        let variant = self.emit(SsaOp::LoadGlobalIdx(slot), BackendTy::enumeration(enum_id));
        if args.is_empty() {
            return Ok(variant);
        }
        if args.iter().any(vn_tir::TirArg::is_spread) {
            return self.lower_call(variant, args, ty);
        }
        let mut payload = args
            .iter()
            .map(|a| self.lower_expr(a.value()))
            .collect::<Result<Vec<_>>>()?;
        while payload.len() < fields {
            payload.push(self.emit(SsaOp::ConstNull, BackendTy::Dynamic(DynReason::Boxed)));
        }
        Ok(self.emit(
            SsaOp::NewVariant {
                template: variant,
                tag,
                shared,
                payload,
            },
            ty,
        ))
    }
}
