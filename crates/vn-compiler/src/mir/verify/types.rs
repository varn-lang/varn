use vn_types::mir::{MirInst, MirOp, MirProto};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::{SsaBinOp, SsaOp, SsaTerm, SsaUnOp, ValueId};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Repr {
    Int,
    Float,
    Bool,
    Char,
    Variant,
    Tagged,
}

fn repr(kind: SlotKind) -> Repr {
    match kind {
        SlotKind::Int | SlotKind::U64 => Repr::Int,
        SlotKind::Float | SlotKind::F32 => Repr::Float,
        SlotKind::Bool => Repr::Bool,
        SlotKind::Char => Repr::Char,
        SlotKind::Variant => Repr::Variant,
        SlotKind::Str | SlotKind::Ref | SlotKind::Dynamic => Repr::Tagged,
    }
}

fn expect(mir: &MirProto, value: ValueId, wanted: Repr, role: &str) -> Result<(), String> {
    let held = repr(mir.value_ty(value));
    if held == wanted {
        Ok(())
    } else {
        Err(format!(
            "{}: {role} v{} is {held:?}, expected {wanted:?}",
            mir.name, value.0
        ))
    }
}

fn binary_operands(op: SsaBinOp) -> Option<Repr> {
    use SsaBinOp::*;
    match op {
        IntAdd | IntSub | IntMul | IntDiv | IntMod | IntPow | IntEq | IntNe | IntLt | IntLe
        | IntGt | IntGe | IntAnd | IntOr | IntXor | IntShl | IntShr | IntUshr | U64(_) => {
            Some(Repr::Int)
        }
        FloatAdd | FloatSub | FloatMul | FloatDiv | FloatMod | FloatPow | FloatEq | FloatNe
        | FloatLt | FloatLe | FloatGt | FloatGe => Some(Repr::Float),
        StrConcat | StrAppend | StrEq | StrNe | BitsEq | BitsNe | Dyn(_) => None,
    }
}

fn unary_operand(op: SsaUnOp) -> Option<Repr> {
    match op {
        SsaUnOp::NegInt | SsaUnOp::BitNotInt => Some(Repr::Int),
        SsaUnOp::NegFloat => Some(Repr::Float),
        SsaUnOp::Not => Some(Repr::Bool),
        SsaUnOp::StrOwn | SsaUnOp::Dyn(_) => None,
    }
}

pub(super) fn instruction(mir: &MirProto, inst: &MirInst) -> Result<(), String> {
    let view = |value: ValueId| expect(mir, value, Repr::Int, "view");
    match &inst.op {
        MirOp::Source(SsaOp::Binary { op, lhs, rhs }) => {
            binary_operands(*op).map_or(Ok(()), |wanted| {
                expect(mir, *lhs, wanted, "left operand")?;
                expect(mir, *rhs, wanted, "right operand")
            })
        }
        MirOp::Source(SsaOp::Unary { op, operand }) => {
            unary_operand(*op).map_or(Ok(()), |wanted| expect(mir, *operand, wanted, "operand"))
        }
        MirOp::Source(_) => Ok(()),
        MirOp::ArrayView { array, .. } | MirOp::RefreshView { array, .. } => {
            expect(mir, *array, Repr::Tagged, "array")
        }
        MirOp::ElementLoad {
            view: data,
            array,
            index,
            checked: _,
        } => {
            view(*data)?;
            expect(mir, *array, Repr::Tagged, "array")?;
            expect(mir, *index, Repr::Int, "index")
        }
        MirOp::ElementStore {
            view: data,
            array,
            index,
            value: _,
            checked: _,
        } => {
            view(*data)?;
            expect(mir, *array, Repr::Tagged, "array")?;
            expect(mir, *index, Repr::Int, "index")
        }
        MirOp::TextLoad {
            view: data,
            text,
            index,
            read: _,
        } => {
            view(*data)?;
            expect(mir, *text, Repr::Tagged, "text")?;
            expect(mir, *index, Repr::Int, "index")
        }
        MirOp::Covers { guards } => guards.iter().try_for_each(|(data, _)| view(*data)),
        MirOp::Forward { value } => inst.dest.map_or(Ok(()), |dest| {
            expect(mir, *value, repr(mir.value_ty(dest)), "forwarded value")
        }),
    }
}

pub(super) fn terminator(mir: &MirProto, term: &SsaTerm) -> Result<(), String> {
    let edge = |target: vn_types::ssa::BlockId, args: &[ValueId]| {
        let params = &mir.block(target).params;
        args.iter().zip(params).try_for_each(|(arg, param)| {
            expect(mir, *arg, repr(mir.value_ty(*param)), "edge argument")
        })
    };
    match term {
        SsaTerm::Jump { target, args } => edge(*target, args),
        SsaTerm::Branch {
            cond,
            then_blk,
            then_args,
            else_blk,
            else_args,
        } => {
            expect(mir, *cond, Repr::Bool, "condition")?;
            edge(*then_blk, then_args)?;
            edge(*else_blk, else_args)
        }
        SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => Ok(()),
    }
}
