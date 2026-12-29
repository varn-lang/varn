use crate::clif::emit::cold_block;
use cranelift_codegen::ir::condcodes::FloatCC;
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_core::intrinsic_ops::math::MathOp;
use vn_core::{IntKind, ValueConv};
use vn_types::register_meta::SlotKind;

use super::super::emit::{box_f64, box_int, call_helper_f64, raise_and_leave};
use super::{call, heap, load_value, Ctx, Out};
use vn_types::ssa::ValueId;

fn exec_ctx(ctx: &Ctx<'_>) -> Value {
    heap::exec_ctx(ctx)
}

fn round_half_away(b: &mut FunctionBuilder, x: Value) -> Value {
    let whole = b.ins().trunc(x);
    let diff = b.ins().fsub(x, whole);
    let gap = b.ins().fabs(diff);
    let half = b.ins().f64const(0.5);
    let reaches_half = b.ins().fcmp(FloatCC::GreaterThanOrEqual, gap, half);
    let one = b.ins().f64const(1.0);
    let step = b.ins().fcopysign(one, x);
    let away = b.ins().fadd(whole, step);
    b.ins().select(reaches_half, away, whole)
}

fn math_instruction(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    op: MathOp,
    operands: &[Value],
) -> Value {
    let x = operands[0];
    match op {
        MathOp::Abs => b.ins().fabs(x),
        MathOp::Sqrt => b.ins().sqrt(x),
        MathOp::Floor if ctx.has_round => b.ins().floor(x),
        MathOp::Floor => call_helper_f64(b, ctx.cc, ctx.helpers.math_floor, &[x]),
        MathOp::Ceil if ctx.has_round => b.ins().ceil(x),
        MathOp::Ceil => call_helper_f64(b, ctx.cc, ctx.helpers.math_ceil, &[x]),
        MathOp::Round if ctx.has_round => round_half_away(b, x),
        MathOp::Round => call_helper_f64(b, ctx.cc, ctx.helpers.math_round, &[x]),
        MathOp::Sin => call_helper_f64(b, ctx.cc, ctx.helpers.math_sin, &[x]),
        MathOp::Cos => call_helper_f64(b, ctx.cc, ctx.helpers.math_cos, &[x]),
        MathOp::Tan => call_helper_f64(b, ctx.cc, ctx.helpers.math_tan, &[x]),
        MathOp::Log => call_helper_f64(b, ctx.cc, ctx.helpers.math_log, &[x]),
        MathOp::Exp => call_helper_f64(b, ctx.cc, ctx.helpers.math_exp, &[x]),
        MathOp::Pow => call_helper_f64(b, ctx.cc, ctx.helpers.math_pow, &[x, operands[1]]),
        MathOp::Min => operands[1..]
            .iter()
            .fold(x, |acc, next| b.ins().fmin(acc, *next)),
        MathOp::Max => operands[1..]
            .iter()
            .fold(x, |acc, next| b.ins().fmax(acc, *next)),
    }
}

pub(super) fn emit_intrinsic(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    args: &[ValueId],
    wire: u8,
    dest: Option<ValueId>,
) -> Result<Out, String> {
    if let Some(op) = ctx.mir.plain_math(args, wire) {
        let mut operands = Vec::with_capacity(args.len());
        for arg in args {
            operands.push(load_value(b, ctx, values, *arg)?);
        }
        let result = math_instruction(b, ctx, op, &operands);
        let float_dest = dest.is_some_and(|d| ctx.mir.value_ty(d) == SlotKind::Float);
        return Ok(if float_dest {
            Out::Native(result)
        } else {
            Out::Boxed(box_f64(b, result))
        });
    }
    let ectx = exec_ctx(ctx);
    let receiver = heap::boxed_value(b, ctx, values, object)?;
    let window = call::boxed_window(b, ctx, values, receiver, args)?;
    let wire_v = b.ins().iconst(types::I64, i64::from(wire));
    let count = b.ins().iconst(types::I64, (args.len() + 1) as i64);
    super::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.intrinsic_window,
        &[ectx, wire_v, window, count],
    )?;
    Ok(Out::Boxed(crate::clif::emit::load_native_result(
        b,
        ctx.helpers,
        ectx,
    )))
}

fn emit_narrow(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    value: Value,
    kind: IntKind,
    conv: ValueConv,
) -> Value {
    let fits = if kind == IntKind::U64 {
        b.ins()
            .icmp_imm_s(IntCC::SignedGreaterThanOrEqual, value, 0)
    } else {
        let lowest = kind.min() as i64;
        let span = (kind.max() - kind.min()) as i64;
        let offset = b.ins().iadd_imm_s(value, -lowest);
        b.ins()
            .icmp_imm_u(IntCC::UnsignedLessThanOrEqual, offset, span)
    };
    let outside = cold_block(b);
    let inside = b.create_block();
    let (landing, err_ret) = ctx.exits(b);
    b.ins().brif(fits, inside, &[], outside, &[]);

    b.switch_to_block(outside);
    super::props::emit_unwind(b, ctx);
    let conv = b.ins().iconst(types::I64, conv as i64);
    let boxed = box_int(b, value);
    let (tag, payload) = b.ins().isplit(boxed);
    raise_and_leave(
        b,
        ctx.cc,
        ctx.exec_ctx,
        ctx.helpers.convert,
        &[conv, tag, payload],
        ctx.helpers.jit_error_flag_offset as i32,
        ctx.helpers.jit_native_result_offset as i32,
        landing,
        err_ret,
        super::exceptions::site(ctx).as_ref(),
    );

    b.switch_to_block(inside);
    value
}

fn emit_whole(b: &mut FunctionBuilder, ctx: &Ctx<'_>, value: Value) -> Result<Value, String> {
    const TWO_POW_63: f64 = 9_223_372_036_854_775_808.0;
    let in_range = b.create_block();
    let rejected = cold_block(b);
    let merge = b.create_block();
    b.append_block_param(merge, types::I64);

    let limit = b.ins().f64const(TWO_POW_63);
    let magnitude = b.ins().fabs(value);
    let fits = b.ins().fcmp(FloatCC::LessThan, magnitude, limit);
    b.ins().brif(fits, in_range, &[], rejected, &[]);

    b.switch_to_block(in_range);
    let whole = b.ins().fcvt_to_sint(types::I64, value);
    let back = b.ins().fcvt_from_sint(types::F64, whole);
    let exact = b.ins().fcmp(FloatCC::Equal, back, value);
    b.ins().brif(exact, merge, &[whole.into()], rejected, &[]);

    b.switch_to_block(rejected);
    let boxed = box_f64(b, value);
    let converted = convert_boxed(b, ctx, boxed, ValueConv::FloatToInt)?;
    super::store::drop_home_addrs(ctx);
    let (_, payload) = b.ins().isplit(converted);
    b.ins().jump(merge, &[payload.into()]);

    b.switch_to_block(merge);
    Ok(b.block_params(merge)[0])
}

pub(super) fn emit_convert(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
    conv: ValueConv,
) -> Result<Out, String> {
    if ctx.mir.is_inline_convert(operand, conv) {
        let a = load_value(b, ctx, values, operand)?;
        return Ok(Out::Native(b.ins().fcvt_from_sint(types::F64, a)));
    }
    if ctx.mir.reinterprets(operand, conv) {
        return Ok(Out::Native(load_value(b, ctx, values, operand)?));
    }
    if ctx.mir.inline_whole(operand, conv) {
        let a = load_value(b, ctx, values, operand)?;
        return Ok(Out::Native(emit_whole(b, ctx, a)?));
    }
    if let Some(kind) = ctx.mir.inline_narrow(operand, conv) {
        let a = load_value(b, ctx, values, operand)?;
        return Ok(Out::Native(emit_narrow(b, ctx, a, kind, conv)));
    }
    let boxed = heap::boxed_value(b, ctx, values, operand)?;
    Ok(Out::Boxed(convert_boxed(b, ctx, boxed, conv)?))
}

pub(super) fn convert_boxed(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    boxed: Value,
    conv: ValueConv,
) -> Result<Value, String> {
    let ectx = exec_ctx(ctx);
    let (tag, payload) = b.ins().isplit(boxed);
    let Some(expected) = Expected::of(conv) else {
        let conv_v = b.ins().iconst(types::I64, conv as i64);
        super::exceptions::call_checked(
            b,
            ctx,
            ctx.helpers.convert,
            &[ectx, conv_v, tag, payload],
        )?;
        return Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx));
    };

    let pass = crate::clif::emit::following_block(b);
    let slow = cold_block(b);
    let merge = crate::clif::emit::following_block(b);
    b.append_block_param(merge, types::I128);
    let kind = b
        .ins()
        .band_imm_u(tag, vn_types::vm_value::KIND_MASK as i64);
    let after_null = if expected.nullable {
        let is_null = b.ins().icmp_imm_u(
            cranelift_codegen::ir::condcodes::IntCC::Equal,
            kind,
            vn_types::vm_value::KIND_NULL as i64,
        );
        let next = crate::clif::emit::following_block(b);
        b.ins().brif(is_null, pass, &[], next, &[]);
        next
    } else {
        let next = crate::clif::emit::following_block(b);
        b.ins().jump(next, &[]);
        next
    };
    b.switch_to_block(after_null);
    match expected.kind {
        ExpectedKind::Str => {
            call::emit_is_str(b, &ctx.helpers.array_layout, tag, payload, pass, slow);
        }
        ExpectedKind::Tag(want) => {
            let hit = b.ins().icmp_imm_u(
                cranelift_codegen::ir::condcodes::IntCC::Equal,
                kind,
                want as i64,
            );
            b.ins().brif(hit, pass, &[], slow, &[]);
        }
    }

    b.switch_to_block(pass);
    let same = b.ins().iconcat(tag, payload);
    b.ins().jump(merge, &[same.into()]);

    b.switch_to_block(slow);
    let conv_v = b.ins().iconst(types::I64, conv as i64);
    super::exceptions::call_checked(b, ctx, ctx.helpers.convert, &[ectx, conv_v, tag, payload])?;
    let converted = crate::clif::emit::load_native_result(b, ctx.helpers, ectx);
    b.ins().jump(merge, &[converted.into()]);

    b.switch_to_block(merge);
    Ok(b.block_params(merge)[0])
}

enum ExpectedKind {
    Str,
    Tag(u64),
}

struct Expected {
    kind: ExpectedKind,
    nullable: bool,
}

impl Expected {
    fn of(conv: ValueConv) -> Option<Self> {
        use vn_types::vm_value::{KIND_BOOL, KIND_CHAR, KIND_FLOAT, KIND_INT};
        let (kind, nullable) = match conv {
            ValueConv::ExpectStr => (ExpectedKind::Str, false),
            ValueConv::ExpectStrOrNull => (ExpectedKind::Str, true),
            ValueConv::ExpectBool => (ExpectedKind::Tag(KIND_BOOL), false),
            ValueConv::ExpectBoolOrNull => (ExpectedKind::Tag(KIND_BOOL), true),
            ValueConv::ExpectChar => (ExpectedKind::Tag(KIND_CHAR), false),
            ValueConv::ExpectVariant => (ExpectedKind::Tag(vn_types::vm_value::KIND_ENUM), false),
            ValueConv::ExpectInt => (ExpectedKind::Tag(KIND_INT), false),
            ValueConv::ExpectIntOrNull => (ExpectedKind::Tag(KIND_INT), true),
            ValueConv::ExpectFloat => (ExpectedKind::Tag(KIND_FLOAT), false),
            ValueConv::ExpectFloatOrNull => (ExpectedKind::Tag(KIND_FLOAT), true),
            ValueConv::ExpectRef => (ExpectedKind::Tag(vn_types::vm_value::KIND_HEAP), true),
            ValueConv::IntToFloat
            | ValueConv::FloatToInt
            | ValueConv::IntToBigInt
            | ValueConv::BigIntToInt
            | ValueConv::IntToDecimal
            | ValueConv::DecimalToInt
            | ValueConv::DynToInt
            | ValueConv::DynToFloat
            | ValueConv::BigIntToFloat
            | ValueConv::FloatToBigInt
            | ValueConv::DecimalToFloat
            | ValueConv::FloatToDecimal
            | ValueConv::BigIntToDecimal
            | ValueConv::DecimalToBigInt
            | ValueConv::NarrowI8
            | ValueConv::NarrowI16
            | ValueConv::NarrowI32
            | ValueConv::NarrowU8
            | ValueConv::NarrowU16
            | ValueConv::NarrowU32
            | ValueConv::NarrowU64
            | ValueConv::NarrowF32
            | ValueConv::U64ToBits
            | ValueConv::U64FromBits => return None,
        };
        Some(Expected { kind, nullable })
    }
}
