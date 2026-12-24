use rustc_hash::FxHashSet;

use vn_types::mir::MirProto;
use vn_types::ssa::ValueId;
use vn_types::ssa::{SsaBinOp, SsaOp, SsaTerm};

#[derive(Clone, Copy, PartialEq)]
enum Bound {
    Below,

    Above,
}

pub(super) fn in_range_steps(
    mir: &MirProto,
    preds: &[Vec<usize>],
    rpo_pos: &[usize],
    reached: &[bool],
) -> FxHashSet<ValueId> {
    let mut def: Vec<Option<&SsaOp>> = vec![None; mir.values.len()];
    for inst in mir.blocks.iter().flat_map(|blk| &blk.insts) {
        if let Some(d) = inst.def() {
            def[d.0 as usize] = inst.op.source();
        }
    }
    let is_one = |v: ValueId| matches!(def[v.0 as usize], Some(SsaOp::ConstInt(1)));

    let mut steps = FxHashSet::default();
    for (header, blk) in mir.blocks.iter().enumerate() {
        if !reached[header] {
            continue;
        }
        let SsaTerm::Branch {
            cond,
            then_blk,
            else_blk,
            ..
        } = &blk.term
        else {
            continue;
        };

        let in_header = blk.insts.iter().any(|i| i.def() == Some(*cond));
        let Some(SsaOp::Binary { op, lhs, rhs }) = def[cond.0 as usize] else {
            continue;
        };
        let (k, bound) = match op {
            SsaBinOp::IntLt => (*lhs, Bound::Below),
            SsaBinOp::IntGt => (*lhs, Bound::Above),
            SsaBinOp::IntAdd
            | SsaBinOp::IntSub
            | SsaBinOp::IntMul
            | SsaBinOp::IntDiv
            | SsaBinOp::IntMod
            | SsaBinOp::IntPow
            | SsaBinOp::IntEq
            | SsaBinOp::IntNe
            | SsaBinOp::IntLe
            | SsaBinOp::IntGe
            | SsaBinOp::IntAnd
            | SsaBinOp::IntOr
            | SsaBinOp::IntXor
            | SsaBinOp::IntShl
            | SsaBinOp::IntShr
            | SsaBinOp::IntUshr
            | SsaBinOp::FloatAdd
            | SsaBinOp::FloatSub
            | SsaBinOp::FloatMul
            | SsaBinOp::FloatDiv
            | SsaBinOp::FloatMod
            | SsaBinOp::FloatPow
            | SsaBinOp::FloatEq
            | SsaBinOp::FloatNe
            | SsaBinOp::FloatLt
            | SsaBinOp::FloatLe
            | SsaBinOp::FloatGt
            | SsaBinOp::FloatGe
            | SsaBinOp::StrConcat
            | SsaBinOp::StrAppend
            | SsaBinOp::StrEq
            | SsaBinOp::StrNe
            | SsaBinOp::BitsEq
            | SsaBinOp::BitsNe
            | SsaBinOp::U64(_)
            | SsaBinOp::Dyn(_) => continue,
        };
        let (k, bound) = if blk.params.contains(&k) {
            (k, bound)
        } else {
            let flipped = match bound {
                Bound::Below => Bound::Above,
                Bound::Above => Bound::Below,
            };
            (*rhs, flipped)
        };
        if !in_header || !blk.params.contains(&k) {
            continue;
        }
        let body = vn_types::mir::loop_body(preds, rpo_pos, reached, header);
        if body.is_empty()
            || !body.contains(&(then_blk.0 as usize))
            || body.contains(&(else_blk.0 as usize))
        {
            continue;
        }
        for &b in body.iter().filter(|&&b| b != header) {
            for inst in &mir.blocks[b].insts {
                let (Some(d), Some(SsaOp::Binary { op, lhs, rhs })) =
                    (inst.def(), inst.op.source())
                else {
                    continue;
                };
                let proven = match op {
                    SsaBinOp::IntAdd if bound == Bound::Below => {
                        (*lhs == k && is_one(*rhs)) || (*rhs == k && is_one(*lhs))
                    }
                    SsaBinOp::IntSub if bound == Bound::Above => *lhs == k && is_one(*rhs),
                    SsaBinOp::IntAdd
                    | SsaBinOp::IntSub
                    | SsaBinOp::IntMul
                    | SsaBinOp::IntDiv
                    | SsaBinOp::IntMod
                    | SsaBinOp::IntPow
                    | SsaBinOp::IntEq
                    | SsaBinOp::IntNe
                    | SsaBinOp::IntLt
                    | SsaBinOp::IntLe
                    | SsaBinOp::IntGt
                    | SsaBinOp::IntGe
                    | SsaBinOp::IntAnd
                    | SsaBinOp::IntOr
                    | SsaBinOp::IntXor
                    | SsaBinOp::IntShl
                    | SsaBinOp::IntShr
                    | SsaBinOp::IntUshr
                    | SsaBinOp::FloatAdd
                    | SsaBinOp::FloatSub
                    | SsaBinOp::FloatMul
                    | SsaBinOp::FloatDiv
                    | SsaBinOp::FloatMod
                    | SsaBinOp::FloatPow
                    | SsaBinOp::FloatEq
                    | SsaBinOp::FloatNe
                    | SsaBinOp::FloatLt
                    | SsaBinOp::FloatLe
                    | SsaBinOp::FloatGt
                    | SsaBinOp::FloatGe
                    | SsaBinOp::StrConcat
                    | SsaBinOp::StrAppend
                    | SsaBinOp::StrEq
                    | SsaBinOp::StrNe
                    | SsaBinOp::BitsEq
                    | SsaBinOp::BitsNe
                    | SsaBinOp::U64(_)
                    | SsaBinOp::Dyn(_) => false,
                };
                if proven {
                    steps.insert(d);
                }
            }
        }
    }
    steps
}
