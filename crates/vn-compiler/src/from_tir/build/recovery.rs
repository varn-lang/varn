use super::context::{Builder, Result};
use crate::from_tir::pinning::assigned_from_outside;
use crate::ssa::ir::{SsaVar, Value};
use vn_tir::{BackendTy, TirStmt};
use vn_types::ssa::SsaOp;

pub(super) struct Recovery {
    vars: Vec<(SsaVar, BackendTy)>,
}

impl<'m> Builder<'m> {
    pub(super) fn open_recovery(&mut self, body: &[TirStmt]) -> Result<()> {
        let mut vars = Vec::new();
        for var in assigned_from_outside(body) {
            if self.pinned.contains(&var) {
                continue;
            }
            let value = self.read_var(var, self.current)?;
            if !self.is_recoverable(var) {
                self.emit_effect(SsaOp::StoreCaptured { var, value });
            }
            vars.push((var, self.value_ty(value)));
        }
        self.recoveries.push(Recovery { vars });
        Ok(())
    }

    fn is_recoverable(&self, var: SsaVar) -> bool {
        self.recoveries
            .iter()
            .any(|open| open.vars.iter().any(|(held, _)| *held == var))
    }

    pub(super) fn keep_recoverable(&mut self, var: SsaVar, value: Value) {
        if !self.is_recoverable(var) {
            return;
        }
        self.emit_effect(SsaOp::StoreCaptured { var, value });
        let stored = self.value_ty(value);
        let declared = self.declared.get(&var).copied();
        for open in &mut self.recoveries {
            for (held, ty) in &mut open.vars {
                if *held == var && *ty != stored {
                    *ty = declared.unwrap_or(BackendTy::Dynamic(vn_tir::DynReason::Boxed));
                }
            }
        }
    }

    pub(super) fn close_recovery(&mut self) -> Result<Recovery> {
        self.recoveries.pop().ok_or_else(|| {
            crate::OptError::Internal("from_tir: a try closes without opening".to_owned())
        })
    }

    pub(super) fn recover(&mut self, recovery: Recovery) {
        for (var, ty) in recovery.vars {
            let value = self.emit(SsaOp::LoadCaptured { var }, ty);
            self.write_var(var, self.current, value);
        }
    }
}
