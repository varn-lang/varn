use crate::clif::emit::cold_block;
use cranelift_codegen::ir::condcodes::FloatCC;
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_core::intrinsic_ops::math::{MathArity, MathOp};
use vn_core::{IntKind, NumKind, ValueConv};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::SsaProto;

use super::super::emit::{box_f64, box_int, call_helper_f64};
use super::{call, heap, load_value, Ctx, Out};
use vn_types::ssa::ValueId;

fn exec_ctx(ctx: &Ctx<'_>) -> Value {
    heap::exec_ctx(ctx)
}

pub(super) fn numeric_math(ssa: &SsaProto, args: &[ValueId], wire: u8) -> Option<MathOp> {
    let op = MathOp::of_wire(wire)?;
    let arity_fits = match op.arity() {
        MathArity::One => args.len() == 1,
        MathArity::Two => args.len() == 2,
        MathArity::AtLeastOne => !args.is_empty(),
    };
    let all_float = args.iter().all(|arg| ssa.value_ty(*arg) == SlotKind::Float);
    (arity_fits && all_float).then_some(op)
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
    if let Some(op) = numeric_math(ctx.ssa, args, wire) {
        let mut operands = Vec::with_capacity(args.len());
        for arg in args {
            operands.push(load_value(b, ctx, values, *arg)?);
        }
        let result = math_instruction(b, ctx, op, &operands);
        let float_dest = dest.is_some_and(|d| ctx.ssa.value_ty(d) == SlotKind::Float);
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

pub(super) fn is_inline_convert(ssa: &SsaProto, operand: ValueId, conv: ValueConv) -> bool {
    conv == ValueConv::IntToFloat && ssa.value_ty(operand) == SlotKind::Int
}

fn inline_narrow(ssa: &SsaProto, operand: ValueId, conv: ValueConv) -> Option<IntKind> {
    if ssa.value_ty(operand) != SlotKind::Int {
        return None;
    }
    match conv.narrowed()? {
        NumKind::Int(kind @ (IntKind::I8 | IntKind::I16 | IntKind::I32)) => Some(kind),
        NumKind::Int(kind @ (IntKind::U8 | IntKind::U16 | IntKind::U32)) => Some(kind),
        NumKind::Int(IntKind::U64) => Some(IntKind::U64),
        NumKind::Int(IntKind::I64) | NumKind::Float(_) => None,
    }
}

pub(super) fn keeps_heap_views(ssa: &SsaProto, operand: ValueId, conv: ValueConv) -> bool {
    is_inline_convert(ssa, operand, conv)
        || reinterprets(ssa, operand, conv)
        || inline_narrow(ssa, operand, conv).is_some()
}

fn reinterprets(ssa: &SsaProto, operand: ValueId, conv: ValueConv) -> bool {
    matches!(
        (conv, ssa.value_ty(operand)),
        (ValueConv::U64ToBits | ValueConv::NarrowU64, SlotKind::U64)
            | (ValueConv::U64FromBits, SlotKind::Int)
    )
}

fn emit_narrow(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    value: Value,
    kind: IntKind,
    conv: ValueConv,
) -> Result<Value, String> {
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
    let merge = b.create_block();
    b.ins().brif(fits, merge, &[], outside, &[]);

    b.switch_to_block(outside);
    let boxed = box_int(b, value);
    convert_boxed(b, ctx, boxed, conv)?;
    super::store::drop_home_addrs(ctx);
    b.ins().jump(merge, &[]);

    b.switch_to_block(merge);
    Ok(value)
}

pub(super) fn emit_convert(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
    conv: ValueConv,
) -> Result<Out, String> {
    if is_inline_convert(ctx.ssa, operand, conv) {
        let a = load_value(b, ctx, values, operand)?;
        return Ok(Out::Native(b.ins().fcvt_from_sint(types::F64, a)));
    }
    if reinterprets(ctx.ssa, operand, conv) {
        return Ok(Out::Native(load_value(b, ctx, values, operand)?));
    }
    if let Some(kind) = inline_narrow(ctx.ssa, operand, conv) {
        let a = load_value(b, ctx, values, operand)?;
        return Ok(Out::Native(emit_narrow(b, ctx, a, kind, conv)?));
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

    let pass = b.create_block();
    let slow = cold_block(b);
    let merge = b.create_block();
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
        let next = b.create_block();
        b.ins().brif(is_null, pass, &[], next, &[]);
        next
    } else {
        let next = b.create_block();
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
