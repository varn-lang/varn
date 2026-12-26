use super::context::{Builder, Result};
use super::inline_dispatch::Dispatch;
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
            if let Resolution::Local(id) = callee.res
                && let Some(value) =
                    self.try_inline_closure_call(id.0, args, CallSite::Awaited, ty)?
            {
                return Ok(Some(value));
            }
            if future.res.native_op().is_some()
                || matches!(
                    future.res,
                    Resolution::NativeGlobal(_) | Resolution::Intrinsic(_)
                )
                || self.is_known_closure(&callee.res)
            {
                return Ok(None);
            }
            let dispatch = Dispatch::Function(callee.ty);
            let Some(plan) = self.dispatch_plan(dispatch, callee.ty, "", args, CallSite::Awaited)
            else {
                return Ok(None);
            };
            let function = self.lower_expr(callee)?;
            return self
                .inline_dispatch(plan, function, ty, Some(future.ty))
                .map(Some);
        }
        let TirExprKind::MethodCall { recv, name, args } = &future.kind else {
            return Ok(None);
        };
        if let Resolution::InterfaceMember(selector) = future.res {
            return self.try_inline_awaited_dispatch(Dispatch::Selector(selector), future, ty);
        }
        if future.res.native_op().is_some() {
            return Ok(None);
        }
        let Some(func) = self.inlinable_method(recv, name, args, CallSite::Awaited) else {
            let Resolution::VtableSlot(slot) = future.res else {
                return Ok(None);
            };
            let dispatch = Dispatch::Slot(slot);
            return self.try_inline_awaited_dispatch(dispatch, future, ty);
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

    fn try_inline_awaited_dispatch(
        &mut self,
        dispatch: Dispatch,
        future: &TirExpr,
        ty: BackendTy,
    ) -> Result<Option<Value>> {
        let TirExprKind::MethodCall { recv, name, args } = &future.kind else {
            return Ok(None);
        };
        let Some(plan) = self.dispatch_plan(dispatch, recv.ty, name, args, CallSite::Awaited)
        else {
            return Ok(None);
        };
        let receiver = self.lower_expr(recv)?;
        self.inline_dispatch(plan, receiver, ty, Some(future.ty))
            .map(Some)
    }
}
