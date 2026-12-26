use super::{boxed, Ctx};
use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{
    condcodes::{FloatCC, IntCC},
    types, InstBuilder, Value, ValueDef,
};
use cranelift_frontend::FunctionBuilder;
use vn_types::ssa::{SsaBinOp, SsaUnOp};

pub(super) fn emit_bin(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    op: SsaBinOp,
    a: Value,
    c: Value,

    in_range: bool,
    no_overflow: bool,
) -> Result<Value, String> {
    use SsaBinOp::*;
    if matches!(op, IntDiv | IntMod) {
        return Ok(super::int_div::emit(b, ctx, op, a, c));
    }
    if op == FloatPow {
        let power = ctx.helpers.math_pow;
        return Ok(super::super::emit::call_helper_f64(
            b,
            ctx.cc,
            power,
            &[a, c],
        ));
    }
    if op == IntPow {
        return int_power(b, ctx, a, c);
    }
    if op == FloatMod {
        return boxed::emit_bin(b, ctx, op, a, c, true);
    }
    Ok(match op {
        IntAdd if in_range || no_overflow => b.ins().iadd(a, c),
        IntSub if in_range || no_overflow => b.ins().isub(a, c),
        IntMul if no_overflow => b.ins().imul(a, c),
        IntAdd | IntSub | IntMul => checked_int(b, ctx, op, a, c),
        IntAnd => b.ins().band(a, c),
        IntOr => b.ins().bor(a, c),
        IntXor => b.ins().bxor(a, c),
        IntShl => {
            let r = b.ins().ishl(a, c);
            checked_shift(b, ctx, r, ctx.helpers.shl, a, c)
        }
        IntShr => {
            let r = b.ins().sshr(a, c);
            checked_shift(b, ctx, r, ctx.helpers.shr, a, c)
        }
        IntUshr => {
            let r = b.ins().ushr(a, c);
            checked_shift(b, ctx, r, ctx.helpers.ushr, a, c)
        }
        IntEq => bool_i64(b, IntCC::Equal, a, c),
        IntNe => bool_i64(b, IntCC::NotEqual, a, c),
        IntLt => bool_i64(b, IntCC::SignedLessThan, a, c),
        IntLe => bool_i64(b, IntCC::SignedLessThanOrEqual, a, c),
        IntGt => bool_i64(b, IntCC::SignedGreaterThan, a, c),
        IntGe => bool_i64(b, IntCC::SignedGreaterThanOrEqual, a, c),

        FloatAdd => b.ins().fadd(a, c),
        FloatSub => b.ins().fsub(a, c),
        FloatMul => b.ins().fmul(a, c),
        FloatDiv => b.ins().fdiv(a, c),
        FloatEq => bool_f64(b, FloatCC::Equal, a, c),
        FloatNe => bool_f64(b, FloatCC::NotEqual, a, c),
        FloatLt => bool_f64(b, FloatCC::LessThan, a, c),
        FloatLe => bool_f64(b, FloatCC::LessThanOrEqual, a, c),
        FloatGt => bool_f64(b, FloatCC::GreaterThan, a, c),
        FloatGe => bool_f64(b, FloatCC::GreaterThanOrEqual, a, c),

        U64(_) => return Err("from_mir: a u64 operator is lowered by u64_ops".into()),
        Dyn(_) => return Err("from_mir: a Dyn operator is lowered by dynop".into()),
        StrConcat | StrAppend | StrEq | StrNe | BitsEq | BitsNe => {
            return Err("from_mir: concat is a heap op".into())
        }
        IntDiv | IntMod | IntPow | FloatMod | FloatPow => {
            return Err("from_mir: int div/mod/pow are lowered above".into())
        }
    })
}

pub(super) fn checked_int(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    op: SsaBinOp,
    a: Value,
    c: Value,
) -> Value {
    let helpers = ctx.helpers;
    match op {
        SsaBinOp::IntAdd => {
            let (r, o) = b.ins().sadd_overflow(a, c);
            let undone = undone_operand(b, a, c);
            guarded(b, ctx, helpers.add, r, o, |b| match undone {
                Undone::Left => (b.ins().isub(r, c), c),
                Undone::Right => (a, b.ins().isub(r, a)),
            })
        }
        SsaBinOp::IntSub => {
            let (r, o) = b.ins().ssub_overflow(a, c);
            let undone = undone_operand(b, a, c);
            guarded(b, ctx, helpers.sub, r, o, |b| match undone {
                Undone::Left => (b.ins().iadd(r, c), c),
                Undone::Right => (a, b.ins().isub(a, r)),
            })
        }
        SsaBinOp::IntMul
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
        | SsaBinOp::Dyn(_) => {
            let (r, o) = b.ins().smul_overflow(a, c);
            guarded(b, ctx, helpers.mul, r, o, |_| (a, c))
        }
    }
}

#[derive(Clone, Copy)]
enum Undone {
    Left,
    Right,
}

fn undone_operand(b: &FunctionBuilder, left: Value, right: Value) -> Undone {
    let merged = |v| matches!(b.func.dfg.value_def(v), ValueDef::Param(..));
    if merged(right) && !merged(left) {
        Undone::Right
    } else {
        Undone::Left
    }
}

fn int_power(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    base: Value,
    exponent: Value,
) -> Result<Value, String> {
    let squared = b.create_block();
    let general = cold_block(b);
    let done = b.create_block();
    let power = b.append_block_param(done, types::I64);
    let is_square = b.ins().icmp_imm_u(IntCC::Equal, exponent, 2);
    b.ins().brif(is_square, squared, &[], general, &[]);
    b.switch_to_block(squared);
    let (square, overflow) = b.ins().smul_overflow(base, base);
    let square = guarded(b, ctx, ctx.helpers.pow, square, overflow, |_| {
        (base, exponent)
    });
    b.ins().jump(done, &[square.into()]);
    b.switch_to_block(general);
    let other = boxed::emit_bin(b, ctx, SsaBinOp::IntPow, base, exponent, false)?;
    b.ins().jump(done, &[other.into()]);
    b.switch_to_block(done);
    Ok(power)
}

fn checked_shift(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    r: Value,
    helper: usize,
    a: Value,
    c: Value,
) -> Value {
    let out_of_range = b
        .ins()
        .icmp_imm_u(IntCC::UnsignedGreaterThan, c, vn_core::SHIFT_MAX);
    guarded(b, ctx, helper, r, out_of_range, |_| (a, c))
}

fn guarded(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    helper: usize,
    r: Value,
    fault: Value,
    operands: impl FnOnce(&mut FunctionBuilder) -> (Value, Value),
) -> Value {
    use super::super::emit::guard_overflow;
    let helpers = ctx.helpers;
    let err_off = helpers.jit_error_flag_offset as i32;
    let res_off = helpers.jit_native_result_offset as i32;
    let (landing, err_ret) = ctx.exits(b);
    guard_overflow(
        b,
        ctx.cc,
        ctx.exec_ctx,
        helper,
        r,
        fault,
        operands,
        err_off,
        res_off,
        landing,
        err_ret,
        super::exceptions::site_store(ctx).as_ref(),
        |b| super::props::emit_unwind(b, ctx),
    )
}

pub(super) fn emit_un(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    op: SsaUnOp,
    a: Value,
) -> Result<Value, String> {
    use super::super::emit::{box_int, raise_and_leave};
    Ok(match op {
        SsaUnOp::NegInt => {
            let cc = ctx.cc;
            let helpers = ctx.helpers;
            let err_off = helpers.jit_error_flag_offset as i32;
            let res_off = helpers.jit_native_result_offset as i32;
            let (landing, err_ret) = ctx.exits(b);
            let neg = b.ins().ineg(a);
            let fits = b.ins().icmp_imm_u(IntCC::NotEqual, a, i64::MIN);
            let raise = cold_block(b);
            let cont = b.create_block();
            b.ins().brif(fits, cont, &[], raise, &[]);
            b.switch_to_block(raise);
            super::exceptions::note_site(b, ctx);
            let boxed = box_int(b, a);
            let (tag, payload) = b.ins().isplit(boxed);
            raise_and_leave(
                b,
                cc,
                ctx.exec_ctx,
                helpers.negate,
                &[ctx.exec_ctx, tag, payload],
                err_off,
                res_off,
                landing,
                err_ret,
            );
            b.switch_to_block(cont);
            neg
        }
        SsaUnOp::NegFloat => b.ins().fneg(a),
        SsaUnOp::Not => b.ins().bxor_imm_u(a, 1),
        SsaUnOp::BitNotInt => b.ins().bxor_imm_u(a, -1),
        SsaUnOp::StrOwn => return Err("from_mir: owning a text is a heap op".into()),
        SsaUnOp::Dyn(_) => return Err("from_mir: a Dyn operator is lowered by dynop".into()),
    })
}

pub(super) fn bool_i64(b: &mut FunctionBuilder, cc: IntCC, a: Value, c: Value) -> Value {
    let bit = b.ins().icmp(cc, a, c);
    b.ins().uextend(types::I64, bit)
}

pub(super) fn bool_f64(b: &mut FunctionBuilder, cc: FloatCC, a: Value, c: Value) -> Value {
    let bit = b.ins().fcmp(cc, a, c);
    b.ins().uextend(types::I64, bit)
}
