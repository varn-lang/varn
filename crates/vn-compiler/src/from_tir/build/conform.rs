use super::context::{Builder, Result};
use crate::from_tir::describe::Describer;
use crate::ssa::ir::Value;
use std::sync::Arc;
use vn_tir::BackendTy;
use vn_tir::DynReason;
use vn_types::ssa::SsaOp;

pub(super) fn is_structural(ty: BackendTy) -> bool {
    matches!(
        ty,
        BackendTy::Literal(_)
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Tuple(_)
            | BackendTy::Enum(_)
            | BackendTy::Fn(_)
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Record(_)
            | BackendTy::Dynamic(vn_tir::DynReason::Interface(_) | vn_tir::DynReason::Union(_))
    )
}

impl<'m> Builder<'m> {
    pub(super) fn lower_conform(
        &mut self,
        v: Value,
        node_ty: BackendTy,
        ty: BackendTy,
        kind: vn_tir::CheckKind,
    ) -> Result<Value> {
        let op = match kind {
            vn_tir::CheckKind::Conform => vn_core::runtime_ops::RuntimeOp::Conform,
            vn_tir::CheckKind::Decode => vn_core::runtime_ops::RuntimeOp::Decode,
        };
        self.lower_conform_op(v, node_ty, ty, op.id())
    }

    pub(super) fn lower_conform_op(
        &mut self,
        v: Value,
        node_ty: BackendTy,
        ty: BackendTy,
        op_id: u64,
    ) -> Result<Value> {
        let mut describer = Describer::new(self.tir);
        let desc = describer.describe(node_ty)?;
        let text = self.emit(SsaOp::ConstStr(Arc::from(desc.encode())), BackendTy::Str);
        let mut args = vec![text];
        for name in &describer.witnesses {
            args.push(self.emit(
                self.global_load(name),
                BackendTy::Dynamic(DynReason::Runtime),
            ));
        }
        let checked = self.emit(
            SsaOp::CallNativeOp {
                object: v,
                args,
                op_id,
            },
            BackendTy::Dynamic(DynReason::Boxed),
        );
        Ok(self.emit(SsaOp::Cast { operand: checked }, ty))
    }
}
