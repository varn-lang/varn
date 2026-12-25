use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use vn_tir::inlinable::CallSite;
use vn_tir::{BackendTy, Resolution, TirExpr, TirExprKind};
use vn_types::ssa::SsaOp;

impl<'m> Builder<'m> {
    pub(super) fn lower_await(&mut self, future: &TirExpr, ty: BackendTy) -> Result<Value> {
        if let Some(result) = self.try_inline_awaited(future, ty)? {
            return Ok(result);
        }
        let operand = self.lower_expr(future)?;
        Ok(self.emit(SsaOp::Await { operand }, ty))
    }

    fn try_inline_awaited(&mut self, future: &TirExpr, ty: BackendTy) -> Result<Option<Value>> {
        if let TirExprKind::Call { callee, args } = &future.kind {
            if let Resolution::DirectFn(func) = future.res {
                return self.try_inline_direct_call(func, args, CallSite::Awaited, ty);
            }
            if let Resolution::Local(id) = callee.res {
                return self.try_inline_closure_call(id.0, args, CallSite::Awaited, ty);
            }
            return Ok(None);
        }
        let TirExprKind::MethodCall { recv, name, args } = &future.kind else {
            return Ok(None);
        };
        if let Resolution::InterfaceMember(selector) = future.res {
            let Some(plan) = self.interface_plan(name, args, CallSite::Awaited) else {
                return Ok(None);
            };
            let receiver = self.lower_expr(recv)?;
            return self
                .inline_interface_call(plan, receiver, selector, ty, Some(future.ty))
                .map(Some);
        }
        if future.res.native_op().is_some() {
            return Ok(None);
        }
        let Some(func) = self.inlinable_method(recv, name, args, CallSite::Awaited) else {
            return Ok(None);
        };
        let receiver = self.lower_expr(recv)?;
        self.try_inline_body_call(
            func,
            args,
            CallSite::Awaited,
            ty,
            false,
            Some(receiver),
            None,
        )
    }
}
