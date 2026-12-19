use vn_types::ssa::{SsaOp, SsaProto, Views};

pub(super) fn may_collect(ssa: &SsaProto, op: &SsaOp) -> bool {
    let allocation_free = matches!(
        op,
        SsaOp::ConstStr(_)
            | SsaOp::ConstChar(_)
            | SsaOp::ConstBigInt(_)
            | SsaOp::ConstDecimal(_)
            | SsaOp::ConstType(_)
            | SsaOp::This
    );
    !allocation_free && !keeps_views(ssa, op)
}

pub(super) fn keeps_views(ssa: &SsaProto, op: &SsaOp) -> bool {
    match op.effects().views {
        Views::Kept => true,
        Views::Lost => false,
        Views::IfPlainMath => {
            matches!(op, SsaOp::IntrinsicCall { args, wire, .. }
                if super::numeric::numeric_math(ssa, args, *wire).is_some())
        }
        Views::IfPlainConvert => {
            matches!(op, SsaOp::Convert { operand, conv }
                if super::numeric::keeps_heap_views(ssa, *operand, *conv))
        }
    }
}
