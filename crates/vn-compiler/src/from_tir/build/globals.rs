use super::context::Builder;
use crate::ssa::ir::Value;
use std::sync::Arc;
use vn_tir::BackendTy;
use vn_types::ssa::SsaOp;

impl<'m> Builder<'m> {
    pub(super) fn gname(&self, name: &str) -> Arc<str> {
        Arc::from(format!(
            "{}::{}",
            self.tir.source_file.replace('\\', "/"),
            name
        ))
    }

    pub(super) fn gslot(&self, bare: &str) -> Option<u32> {
        self.tir
            .global_names
            .iter()
            .position(|n| n.as_ref() == bare)
            .map(|i| i as u32)
    }

    pub(super) fn global_load(&self, bare: &str) -> SsaOp {
        match self.gslot(bare) {
            Some(slot) => SsaOp::LoadGlobalIdx(slot),
            None => match vn_core::abi::native_global_index(bare) {
                Some(native) => SsaOp::LoadNativeGlobalIdx(native),
                None => SsaOp::LoadGlobal(self.gname(bare)),
            },
        }
    }

    pub(super) fn global_store(&self, bare: &str, value: Value) -> SsaOp {
        match self.gslot(bare) {
            Some(slot) => SsaOp::StoreGlobalIdx { slot, value },
            None => SsaOp::StoreGlobal {
                name: self.gname(bare),
                value,
            },
        }
    }

    pub(super) fn widen_for(&mut self, v: Value, held: BackendTy, dest: BackendTy) -> Value {
        if !held.remembers_its_type() || !matches!(dest.representation(), BackendTy::Dynamic(_)) {
            return v;
        }
        match self.remember_type(v, held) {
            Ok(stamped) => self.emit(SsaOp::Cast { operand: stamped }, dest.representation()),
            Err(_) => v,
        }
    }

    pub(super) fn coerce(&mut self, v: Value, target: BackendTy) -> Value {
        let held = self.value_ty(v);
        let v = self.widen_for(v, held, target);
        let target = match target {
            BackendTy::Unique(..) => target,
            other => other.representation(),
        };
        let from = self.value_ty(v);
        if from == target || (from.is_boxed() && target.is_boxed()) {
            v
        } else {
            self.emit(SsaOp::Cast { operand: v }, target)
        }
    }
}
