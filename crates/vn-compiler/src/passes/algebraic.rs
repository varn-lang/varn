use rustc_hash::FxHashMap;
use vn_core::intrinsic_ops::math::MathOp;
use vn_tir::BackendTy;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::{SsaBinOp, SsaOp};

use crate::ssa::ir::{const_ty, Inst, SsaFunc, Value};

pub fn run(func: &mut SsaFunc) -> bool {
    let mut int_const: FxHashMap<Value, i64> = FxHashMap::default();
    let mut float_const: FxHashMap<Value, f64> = FxHashMap::default();
    let mut boxed: FxHashMap<Value, Value> = FxHashMap::default();
    for block in &func.blocks {
        for inst in &block.insts {
            match (inst.dest, &inst.kind) {
                (Some(d), SsaOp::ConstInt(i)) => {
                    int_const.insert(d, *i);
                }
                (Some(d), SsaOp::ConstFloat(f)) => {
                    float_const.insert(d, *f);
                }
                (Some(d), SsaOp::Cast { operand }) if func.slot_of(d) == SlotKind::Dynamic => {
                    boxed.insert(d, *operand);
                }
                _ => {}
            }
        }
    }

    let mut rewrites: FxHashMap<Value, Value> = FxHashMap::default();
    let mut to_const: Vec<(usize, usize, SsaOp)> = Vec::new();
    let mut to_op: Vec<(usize, usize, SsaOp)> = Vec::new();

    for (b, block) in func.blocks.iter().enumerate() {
        for (i, inst) in block.insts.iter().enumerate() {
            let simpler = simplify(inst, &int_const, &float_const)
                .or_else(|| power_operator(func, &inst.kind))
                .or_else(|| unboxed_again(&inst.kind, &boxed));
            match simpler {
                Some(Simplified::Use(v)) => {
                    if let Some(dest) = inst.dest
                        && func.value_ty(v) == func.value_ty(dest)
                    {
                        rewrites.insert(dest, v);
                    }
                }
                Some(Simplified::Const(kind)) => to_const.push((b, i, kind)),
                Some(Simplified::Op(kind)) => to_op.push((b, i, kind)),
                None => {}
            }
        }
    }

    let mut changed = !to_const.is_empty() || !to_op.is_empty();
    for (b, i, kind) in to_op {
        func.blocks[b].insts[i].kind = kind;
    }
    for (b, i, kind) in to_const {
        if let Some(dest) = func.blocks[b].insts[i].dest
            && let Some(ty) = const_ty(&kind)
        {
            func.values[dest.0 as usize].ty = ty;
        }
        func.blocks[b].insts[i].kind = kind;
    }
    changed |= func.replace_uses_with_map(&rewrites);
    changed
}

enum Simplified {
    Use(Value),

    Const(SsaOp),

    Op(SsaOp),
}

fn unboxed_again(kind: &SsaOp, boxed: &FxHashMap<Value, Value>) -> Option<Simplified> {
    let SsaOp::Cast { operand } = kind else {
        return None;
    };
    boxed.get(operand).copied().map(Simplified::Use)
}

fn power_operator(func: &SsaFunc, kind: &SsaOp) -> Option<Simplified> {
    let SsaOp::IntrinsicCall { args, wire, .. } = kind else {
        return None;
    };
    let [base, exponent] = args[..] else {
        return None;
    };
    let is_float = |v: Value| func.value_ty(v) == BackendTy::FLOAT;
    let is_power = *wire == MathOp::Pow.wire() && is_float(base) && is_float(exponent);
    is_power.then_some(Simplified::Op(SsaOp::Binary {
        op: SsaBinOp::FloatPow,
        lhs: base,
        rhs: exponent,
    }))
}

fn simplify(
    inst: &Inst,
    int_const: &FxHashMap<Value, i64>,
    float_const: &FxHashMap<Value, f64>,
) -> Option<Simplified> {
    let SsaOp::Binary { op, lhs, rhs } = &inst.kind else {
        return None;
    };
    let (l, r) = (*lhs, *rhs);

    use vn_types::ssa::SsaBinOp::*;
    match op {
        IntAdd => {
            let li = int_const.get(&l).copied();
            let ri = int_const.get(&r).copied();
            match (li, ri) {
                (_, Some(0)) => Some(Simplified::Use(l)),
                (Some(0), _) => Some(Simplified::Use(r)),
                _ => None,
            }
        }
        IntSub => {
            let ri = int_const.get(&r).copied();
            if ri == Some(0) {
                Some(Simplified::Use(l))
            } else if l == r {
                Some(Simplified::Const(SsaOp::ConstInt(0)))
            } else {
                None
            }
        }
        IntMul => {
            let li = int_const.get(&l).copied();
            let ri = int_const.get(&r).copied();
            match (li, ri) {
                (_, Some(1)) => Some(Simplified::Use(l)),
                (Some(1), _) => Some(Simplified::Use(r)),
                (_, Some(0)) | (Some(0), _) => Some(Simplified::Const(SsaOp::ConstInt(0))),
                _ => None,
            }
        }
        U64(_) => None,
        FloatMul => {
            let is_one = |v: Value| float_const.get(&v).copied() == Some(1.0);
            if is_one(r) {
                Some(Simplified::Use(l))
            } else if is_one(l) {
                Some(Simplified::Use(r))
            } else {
                None
            }
        }
        FloatDiv => {
            let is_one = |v: Value| float_const.get(&v).copied() == Some(1.0);
            is_one(r).then_some(Simplified::Use(l))
        }
        IntPow => (int_const.get(&r).copied() == Some(1)).then_some(Simplified::Use(l)),
        FloatPow => {
            let exponent = float_const.get(&r).copied()?;
            if exponent == 1.0 {
                Some(Simplified::Use(l))
            } else if exponent == 2.0 {
                Some(Simplified::Op(SsaOp::Binary {
                    op: FloatMul,
                    lhs: l,
                    rhs: l,
                }))
            } else {
                None
            }
        }
        IntDiv | IntMod | IntEq | IntNe | IntLt | IntLe | IntGt | IntGe | IntAnd | IntOr
        | IntXor | IntShl | IntShr | IntUshr | FloatAdd | FloatSub | FloatMod | FloatEq
        | FloatNe | FloatLt | FloatLe | FloatGt | FloatGe | StrConcat | StrAppend | StrEq
        | StrNe | BitsEq | BitsNe | Dyn(_) => None,
    }
}
