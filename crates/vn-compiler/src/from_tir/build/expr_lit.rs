use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use vn_tir::TirExpr;
use vn_tir::{BackendTy, DynReason};
use vn_types::ssa::SsaOp;

impl<'m> Builder<'m> {
    pub(super) fn lower_range_lit(
        &mut self,
        start: &TirExpr,
        end: &TirExpr,
        inclusive: bool,
    ) -> Result<Value> {
        let s = self.lower_expr(start)?;
        let e2 = self.lower_expr(end)?;
        Ok(self.emit(
            SsaOp::Range {
                start: s,
                end: e2,
                inclusive,
            },
            BackendTy::Dynamic(DynReason::Runtime),
        ))
    }

    pub(super) fn lower_object_rest(
        &mut self,
        object: &TirExpr,
        skip_keys: &[std::sync::Arc<str>],
    ) -> Result<Value> {
        let o = self.lower_expr(object)?;
        Ok(self.emit(
            SsaOp::ObjectRest {
                object: o,
                skip_keys: skip_keys.to_vec(),
            },
            BackendTy::Dynamic(DynReason::Runtime),
        ))
    }

    pub(super) fn lower_bind_extension(
        &mut self,
        func: &std::sync::Arc<str>,
        recv: &TirExpr,
        ty: BackendTy,
    ) -> Result<Value> {
        let receiver = self.lower_expr(recv)?;
        let target = match self.gslot(func) {
            Some(slot) => SsaOp::LoadGlobalIdx(slot),
            None => SsaOp::LoadGlobal(func.clone()),
        };
        let function = self.emit(target, BackendTy::Dynamic(DynReason::Runtime));
        Ok(self.emit(SsaOp::BindReceiver { receiver, function }, ty))
    }

    pub(super) fn lower_extension_call(
        &mut self,
        func: &std::sync::Arc<str>,
        recv: &TirExpr,
        args: &[vn_tir::TirArg],
        ty: BackendTy,
    ) -> Result<Value> {
        let r = self.lower_expr(recv)?;
        if args.iter().any(vn_tir::TirArg::is_spread) {
            let target = match self.gslot(func) {
                Some(slot) => SsaOp::LoadGlobalIdx(slot),
                None => SsaOp::LoadGlobal(func.clone()),
            };
            let callee = self.emit(target, BackendTy::Dynamic(DynReason::Runtime));
            let (args, _) = self.lower_spreadable(args)?;
            let spread = SsaOp::CallSpread {
                callee,
                receiver: Some(r),
                args,
            };
            return Ok(self.emit(spread, ty));
        }
        let argv = self.lower_tagged_args(args)?;
        Ok(self.emit(
            SsaOp::ExtensionCall {
                func: func.clone(),
                slot: self.gslot(func),
                recv: r,
                args: argv,
            },
            ty,
        ))
    }
}
