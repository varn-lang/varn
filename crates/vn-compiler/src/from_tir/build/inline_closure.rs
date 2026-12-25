use super::context::{Builder, KnownClosure, Result};
use crate::ssa::ir::{SsaVar, Value};
use vn_tir::inlinable::CallSite;
use vn_tir::{BackendTy, TirArg, TirExprKind, TirStmt, TirUpvalue};
use vn_types::ssa::SsaOp;

pub(super) enum UpvalueHome {
    Var(SsaVar),
    Inherited(u32),
}

impl<'m> Builder<'m> {
    pub(super) fn note_closure_binding(&mut self, rest: &[TirStmt], stmt: &TirStmt) {
        let TirStmt::Let {
            local,
            init: Some(init),
            ..
        } = stmt
        else {
            return;
        };
        let TirExprKind::Closure { func, upvalues } = &init.kind else {
            return;
        };
        if !self.inlining.is_empty() || !vn_tir::binding::stays_bound(rest, local.0) {
            return;
        }
        self.known_closures.insert(
            self.local_var(local.0),
            KnownClosure {
                func: *func,
                upvalues: upvalues.clone(),
            },
        );
    }

    pub(super) fn try_inline_closure_call(
        &mut self,
        local: u32,
        args: &[TirArg],
        site: CallSite,
        call_ty: BackendTy,
    ) -> Result<Option<Value>> {
        if !self.inlining.is_empty() {
            return Ok(None);
        }
        let Some(known) = self.known_closures.get(&self.local_var(local)).cloned() else {
            return Ok(None);
        };
        self.try_inline_body_call(
            known.func,
            args,
            site,
            call_ty,
            false,
            None,
            Some(known.upvalues),
        )
    }

    pub(super) fn upvalue_home(&self, index: u32) -> Option<UpvalueHome> {
        let upvalues = self.inlining.last()?.upvalues.as_ref()?;
        Some(match upvalues.get(index as usize)? {
            TirUpvalue::ParentLocal(id) => UpvalueHome::Var(SsaVar::Local(*id)),
            TirUpvalue::ParentParam(i) => UpvalueHome::Var(SsaVar::Param(*i)),
            TirUpvalue::ParentUpvalue(idx) => UpvalueHome::Inherited(*idx),
        })
    }

    pub(super) fn load_upvalue(&mut self, index: u32, ty: BackendTy) -> Result<Value> {
        match self.upvalue_home(index) {
            Some(UpvalueHome::Var(var)) => self.load_var(var, ty),
            Some(UpvalueHome::Inherited(idx)) => Ok(self.emit(SsaOp::LoadUpvalue(idx), ty)),
            None => Ok(self.emit(SsaOp::LoadUpvalue(index), ty)),
        }
    }

    pub(super) fn store_upvalue(&mut self, index: u32, value: Value) {
        match self.upvalue_home(index) {
            Some(UpvalueHome::Var(var)) => self.store_var(var, value),
            Some(UpvalueHome::Inherited(idx)) => {
                self.emit_effect(SsaOp::StoreUpvalue { index: idx, value });
            }
            None => {
                self.emit_effect(SsaOp::StoreUpvalue { index, value });
            }
        }
    }
}
