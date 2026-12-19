use vn_types::mir::{MirOp, MirProto};
use vn_types::ssa::SsaOp;

pub(super) fn may_collect(mir: &MirProto, op: &MirOp) -> bool {
    let allocation_free = matches!(
        op.source(),
        Some(
            SsaOp::ConstStr(_)
                | SsaOp::ConstChar(_)
                | SsaOp::ConstBigInt(_)
                | SsaOp::ConstDecimal(_)
                | SsaOp::ConstType(_)
                | SsaOp::This
        )
    );
    !allocation_free && !mir.keeps_views(op)
}
