use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_core::BinOp;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;

use super::scalar_ops::bool_i64;
use super::{dynop, load_value, Ctx, Out};

pub(super) fn emit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    op: BinOp,
    lhs: ValueId,
    rhs: ValueId,
    dest: Option<SlotKind>,
) -> Result<Out, String> {
    if matches!(op, BinOp::Pow | BinOp::In) {
        return dynop::emit_bin(b, ctx, values, op, lhs, rhs, dest);
    }
    let a = load_value(b, ctx, values, lhs)?;
    let c = load_value(b, ctx, values, rhs)?;
    let (result, fault) = match op {
        BinOp::Add => {
            let (r, o) = b.ins().uadd_overflow(a, c);
            (r, Some(o))
        }
        BinOp::Sub => {
            let (r, o) = b.ins().usub_overflow(a, c);
            (r, Some(o))
        }
        BinOp::Mul => {
            let (r, o) = b.ins().umul_overflow(a, c);
            (r, Some(o))
        }
        BinOp::Div | BinOp::Mod => {
            let zero = b.ins().icmp_imm_u(IntCC::Equal, c, 0);
            let one = b.ins().iconst(types::I64, 1);
            let divisor = b.ins().select(zero, one, c);
            let r = if op == BinOp::Div {
                b.ins().udiv(a, divisor)
            } else {
                b.ins().urem(a, divisor)
            };
            (r, Some(zero))
        }
        BinOp::Shl | BinOp::Shr | BinOp::Ushr => {
            let outside = b
                .ins()
                .icmp_imm_u(IntCC::UnsignedGreaterThan, c, vn_core::SHIFT_MAX);
            let r = if op == BinOp::Shl {
                b.ins().ishl(a, c)
            } else {
                b.ins().ushr(a, c)
            };
            (r, Some(outside))
        }
        BinOp::BitAnd => (b.ins().band(a, c), None),
        BinOp::BitOr => (b.ins().bor(a, c), None),
        BinOp::BitXor => (b.ins().bxor(a, c), None),
        BinOp::Eq => (bool_i64(b, IntCC::Equal, a, c), None),
        BinOp::Ne => (bool_i64(b, IntCC::NotEqual, a, c), None),
        BinOp::Lt => (bool_i64(b, IntCC::UnsignedLessThan, a, c), None),
        BinOp::Le => (bool_i64(b, IntCC::UnsignedLessThanOrEqual, a, c), None),
        BinOp::Gt => (bool_i64(b, IntCC::UnsignedGreaterThan, a, c), None),
        BinOp::Ge => (bool_i64(b, IntCC::UnsignedGreaterThanOrEqual, a, c), None),
        BinOp::Pow | BinOp::In => return Err("from_mir: u64 pow and in take the boxed path".into()),
    };
    let Some(fault) = fault else {
        return Ok(Out::Native(result));
    };
    let raise = cold_block(b);
    let merge = b.create_block();
    b.append_block_param(merge, types::I64);
    b.ins().brif(fault, raise, &[], merge, &[result.into()]);

    b.switch_to_block(raise);
    let Out::Boxed(boxed) = dynop::emit_bin(b, ctx, values, op, lhs, rhs, None)? else {
        return Err("from_mir: a faulting u64 operator yields a boxed value".into());
    };
    let payload = b.ins().isplit(boxed).1;
    super::store::drop_home_addrs(ctx);
    b.ins().jump(merge, &[payload.into()]);

    b.switch_to_block(merge);
    Ok(Out::Native(b.block_params(merge)[0]))
}
