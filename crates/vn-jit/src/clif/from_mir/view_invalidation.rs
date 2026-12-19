use vn_types::mir::MirProto;
use vn_types::ssa::{SsaOp, Views};

pub(super) fn may_collect(mir: &MirProto, op: &SsaOp) -> bool {
    let allocation_free = matches!(
        op,
        SsaOp::ConstStr(_)
            | SsaOp::ConstChar(_)
            | SsaOp::ConstBigInt(_)
            | SsaOp::ConstDecimal(_)
            | SsaOp::ConstType(_)
            | SsaOp::This
    );
    !allocation_free && !keeps_views(mir, op)
}

pub(super) fn keeps_views(mir: &MirProto, op: &SsaOp) -> bool {
    match op.effects().views {
        Views::Kept => true,
        Views::Lost => false,
        Views::IfPlainMath => {
            matches!(op, SsaOp::IntrinsicCall { args, wire, .. }
                if super::numeric::numeric_math(mir, args, *wire).is_some())
        }
        Views::IfPlainConvert => {
            matches!(op, SsaOp::Convert { operand, conv }
                if super::numeric::keeps_heap_views(mir, *operand, *conv))
        }
    }
}
