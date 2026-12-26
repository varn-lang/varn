use super::context::{Builder, Captures, KnownClosure, Result};
use crate::ssa::ir::{SsaVar, Value};
use vn_tir::inlinable::CallSite;
use vn_tir::{BackendTy, Resolution, TirArg, TirExprKind, TirStmt, TirUpvalue};
use vn_types::ssa::SsaOp;

pub(super) enum UpvalueHome {
    Var(SsaVar),
    Cell { closure: Option<Value>, index: u32 },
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

    pub(super) fn is_known_closure(&self, callee: &Resolution) -> bool {
        let Resolution::Local(id) = callee else {
            return false;
        };
        self.known_closures.contains_key(&self.local_var(id.0))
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
            Some(Captures::Declared(known.upvalues)),
        )
    }

    pub(super) fn upvalue_home(&self, index: u32) -> UpvalueHome {
        let captures = self
            .inlining
            .last()
            .and_then(|frame| frame.captures.as_ref());
        let declared = match captures {
            None => None,
            Some(Captures::HeldBy(closure)) => {
                return UpvalueHome::Cell {
                    closure: Some(*closure),
                    index,
                }
            }
            Some(Captures::Declared(upvalues)) => upvalues.get(index as usize),
        };
        let index = match declared {
            Some(TirUpvalue::ParentLocal(id)) => return UpvalueHome::Var(SsaVar::Local(*id)),
            Some(TirUpvalue::ParentParam(i)) => return UpvalueHome::Var(SsaVar::Param(*i)),
            Some(TirUpvalue::ParentUpvalue(inherited)) => *inherited,
            None => index,
        };
        UpvalueHome::Cell {
            closure: None,
            index,
        }
    }

    pub(super) fn load_upvalue(&mut self, index: u32, ty: BackendTy) -> Result<Value> {
        match self.upvalue_home(index) {
            UpvalueHome::Var(var) => self.load_var(var, ty),
            UpvalueHome::Cell { closure, index } => {
                Ok(self.emit(SsaOp::LoadUpvalue { closure, index }, ty))
            }
        }
    }

    pub(super) fn store_upvalue(&mut self, index: u32, value: Value) {
        match self.upvalue_home(index) {
            UpvalueHome::Var(var) => self.store_var(var, value),
            UpvalueHome::Cell { closure, index } => {
                self.emit_effect(SsaOp::StoreUpvalue {
                    closure,
                    index,
                    value,
                });
            }
        }
    }
}
