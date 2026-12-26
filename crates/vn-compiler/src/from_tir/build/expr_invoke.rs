use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use crate::OptError;
use vn_tir::inlinable::CallSite;
use vn_tir::{BackendTy, DynReason};
use vn_tir::{Resolution, TirExpr};
use vn_types::ssa::SsaOp;
mod methods;
use methods::*;

impl<'m> Builder<'m> {
    pub(super) fn lower_call_expr(
        &mut self,
        callee: &TirExpr,
        args: &[vn_tir::TirArg],
        res: &Resolution,
        ty: BackendTy,
    ) -> Result<Value> {
        if let Resolution::Intrinsic(wire) = res {
            let object = self.emit(SsaOp::ConstNull, BackendTy::Dynamic(DynReason::Boxed));
            let argv = self.lower_args(args)?;
            return Ok(self.emit(
                SsaOp::IntrinsicCall {
                    object,
                    args: argv,
                    wire: *wire as u8,
                },
                ty,
            ));
        }
        if let Some(op_id) = res.native_op().filter(|_| !args.is_empty()) {
            let mut argv = self.lower_args(args)?;
            let object = argv.remove(0);
            return Ok(self.emit(
                SsaOp::CallNativeOp {
                    object,
                    args: argv,
                    op_id,
                },
                ty,
            ));
        }
        if let Resolution::NativeGlobal(n) = &callee.res
            && let Some(map) = self.try_lower_map_construction(*n, args, ty)?
        {
            return Ok(map);
        }
        if let Resolution::DirectFn(f) = res {
            if Some(*f) == self.self_fn
                && let Some(v) = self.try_lower_self_call(args, ty)?
            {
                return Ok(v);
            }
            if let Some(v) = self.try_inline_direct_call(*f, args, CallSite::Called, ty)? {
                return Ok(v);
            }
            if !args.iter().any(|a| matches!(a, vn_tir::TirArg::Spread(_)))
                && let Some(tf) = self.tir.function(*f)
            {
                let bare = tf.name.clone();
                let slot = self.gslot(&bare);
                let target = self.gname(&bare);
                let cv = self.emit(
                    self.global_load(&bare),
                    BackendTy::Dynamic(DynReason::Runtime),
                );
                let mut argv = self.lower_args(args)?;
                let shape = self.declared_call_shape(callee.ty, args, &mut argv);
                return Ok(self.emit(
                    SsaOp::CallDirect {
                        target,
                        slot,
                        callee: cv,
                        args: argv,
                        shape,
                    },
                    ty,
                ));
            }
        }
        if let Resolution::Local(id) = &callee.res
            && let Some(v) = self.try_inline_closure_call(id.0, args, CallSite::Called, ty)?
        {
            return Ok(v);
        }
        let dispatch = super::inline_dispatch::Dispatch::Function(callee.ty);
        if !matches!(res, Resolution::DirectFn(_) | Resolution::NativeGlobal(_))
            && !self.is_known_closure(&callee.res)
            && let Some(plan) = self.dispatch_plan(dispatch, callee.ty, "", args, CallSite::Called)
        {
            let function = self.lower_expr(callee)?;
            return self.inline_dispatch(plan, function, ty, None);
        }
        let cv = match res {
            Resolution::DirectFn(f) => {
                let name = self
                    .tir
                    .function(*f)
                    .map(|tf| tf.name.clone())
                    .ok_or(OptError::Unsupported("from_tir: DirectFn out of range"))?;
                self.emit(
                    self.global_load(&name),
                    BackendTy::Dynamic(DynReason::Runtime),
                )
            }
            Resolution::NativeGlobal(n) => self.emit(
                SsaOp::LoadNativeGlobalIdx(*n),
                BackendTy::Dynamic(DynReason::Runtime),
            ),
            Resolution::None
            | Resolution::Local(_)
            | Resolution::Param(_)
            | Resolution::Upvalue(_)
            | Resolution::GlobalSlot(_)
            | Resolution::ModuleSlot { .. }
            | Resolution::FieldSlot(_)
            | Resolution::StaticField(_)
            | Resolution::InterfaceMember(_)
            | Resolution::RecordSlot(_)
            | Resolution::VtableSlot(_)
            | Resolution::Intrinsic(_)
            | Resolution::NativeOp(_)
            | Resolution::NativeDecode { .. }
            | Resolution::EnumVariant { .. }
            | Resolution::ByName { .. } => self.lower_expr(callee)?,
        };
        self.lower_call_typed(cv, args, ty, Some(callee.ty))
    }

    fn try_lower_map_construction(
        &mut self,
        native: u32,
        args: &[vn_tir::TirArg],
        ty: BackendTy,
    ) -> Result<Option<Value>> {
        use vn_core::abi::NATIVE_GLOBALS;
        use vn_core::op_id::KnownOp;
        use vn_core::BuiltinType;
        let Some(global) = NATIVE_GLOBALS.get(native as usize) else {
            return Ok(None);
        };
        let factory = [
            (BuiltinType::Map, KnownOp::MapNew),
            (BuiltinType::Set, KnownOp::SetNew),
            (BuiltinType::Array, KnownOp::ArrayNew),
        ]
        .into_iter()
        .find(|(class, _)| class.name() == global.name);
        let Some((class, op)) = factory else {
            return Ok(None);
        };
        if class != BuiltinType::Map || !matches!(ty, BackendTy::Map(..)) {
            return self.lower_factory_construction(op, args, ty);
        }
        let Some(entries) = map_entries(args) else {
            return self.lower_factory_construction(KnownOp::MapNew, args, ty);
        };
        let by_value = |key: &TirExpr| {
            matches!(
                key.ty.representation(),
                BackendTy::Str | BackendTy::INT | BackendTy::Bool
            )
        };
        if !entries.iter().all(|(key, _)| by_value(key)) {
            return self.lower_factory_construction(KnownOp::MapNew, args, ty);
        }
        let mut lowered = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            let (key_ty, value_ty) = (key.ty, value.ty);
            let key = self.lower_expr(key)?;
            let key = self.remember_number(key, key_ty)?;
            let value = self.lower_expr(value)?;
            let value = self.remember_number(value, value_ty)?;
            lowered.push((key, value));
        }
        Ok(Some(self.emit(SsaOp::BuildMap { pairs: lowered }, ty)))
    }

    fn lower_factory_construction(
        &mut self,
        op: vn_core::op_id::KnownOp,
        args: &[vn_tir::TirArg],
        ty: BackendTy,
    ) -> Result<Option<Value>> {
        if args
            .iter()
            .any(|arg| matches!(arg, vn_tir::TirArg::Spread(_)))
        {
            return Ok(None);
        }
        let argv = self.lower_args(args)?;
        let object = self.emit(SsaOp::ConstNull, BackendTy::Dynamic(DynReason::Boxed));
        Ok(Some(self.emit(
            SsaOp::CallNativeOp {
                object,
                args: argv,
                op_id: op.id(),
            },
            ty,
        )))
    }
}
