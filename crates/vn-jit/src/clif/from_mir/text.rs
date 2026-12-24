use crate::clif::emit::{call_helper, cold_block, load_native_result};
use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_core::char_step::{STEP_CODE_SHIFT, STEP_END};
use vn_types::ssa::ValueId;
use vn_types::vm_value::{
    KIND_HEAP, KIND_INT, KIND_MASK, KIND_SSO, SSO_HIGH_BITS, SSO_MAX_LEN, SSO_TEXT_SHIFT,
};
use vn_types::VmValue;

use super::exceptions::{call_checked, call_checked_value};
use super::heap::{boxed_parts, exec_ctx};
use super::Ctx;

const TRUSTED: MemFlagsData = MemFlagsData::trusted();

struct AsciiBytes {
    data: Value,
    len: Value,
}

fn has_kind(b: &mut FunctionBuilder, tag: Value, kind: u64) -> Value {
    let held = b.ins().band_imm_u(tag, KIND_MASK as i64);
    b.ins().icmp_imm_u(IntCC::Equal, held, kind as i64)
}

fn go_on_if(b: &mut FunctionBuilder, holds: Value, otherwise: Block) {
    let next = b.create_block();
    b.ins().brif(holds, next, &[], otherwise, &[]);
    b.switch_to_block(next);
}

fn short_len(b: &mut FunctionBuilder, tag: Value) -> Value {
    let shifted = b.ins().ushr_imm_u(tag, 8);
    b.ins().band_imm_u(shifted, 0xFF)
}

fn ascii_cell(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    (tag, cell): (Value, Value),
    slow: Block,
) -> AsciiBytes {
    let cells = &ctx.helpers.array_layout;
    let text = &ctx.helpers.str_layout;
    let is_heap = has_kind(b, tag, KIND_HEAP);
    go_on_if(b, is_heap, slow);
    let kind = b
        .ins()
        .uload8(types::I64, TRUSTED, cell, cells.kind_off as i32);
    let is_str = b.ins().icmp_imm_u(IntCC::Equal, kind, cells.str_tag as i64);
    go_on_if(b, is_str, slow);

    let base = b.ins().iadd_imm_u(cell, cells.payload_off as i64);
    let form = b.ins().uload8(types::I64, TRUSTED, base, 0);
    let found = b.create_block();
    let data = b.append_block_param(found, types::I64);
    let len = b.append_block_param(found, types::I64);

    let open = |b: &mut FunctionBuilder, disc: usize, ascii_off: usize, other: Block| {
        let is_form = b.ins().icmp_imm_u(IntCC::Equal, form, disc as i64);
        go_on_if(b, is_form, other);
        let flag = b.ins().uload8(types::I64, TRUSTED, base, ascii_off as i32);
        let state = b.ins().band_imm_u(flag, text.ascii_mask as i64);
        let is_ascii = b
            .ins()
            .icmp_imm_u(IntCC::Equal, state, text.ascii_yes as i64);
        go_on_if(b, is_ascii, slow);
    };
    let word =
        |b: &mut FunctionBuilder, off: usize| b.ins().load(types::I64, TRUSTED, base, off as i32);

    let not_shared = b.create_block();
    open(b, text.shared_disc, text.shared_ascii_off, not_shared);
    let arc = word(b, text.shared_arc_off);
    let bytes = b.ins().iadd_imm_u(arc, text.arc_data_off as i64);
    let count = word(b, text.shared_arc_off + 8);
    b.ins().jump(found, &[bytes.into(), count.into()]);

    b.switch_to_block(not_shared);
    let not_inline = b.create_block();
    open(b, text.inline_disc, text.inline_ascii_off, not_inline);
    let bytes = b.ins().iadd_imm_u(base, text.inline_bytes_off as i64);
    let count = b
        .ins()
        .uload8(types::I64, TRUSTED, base, text.inline_len_off as i32);
    b.ins().jump(found, &[bytes.into(), count.into()]);

    b.switch_to_block(not_inline);
    open(b, text.view_disc, text.view_ascii_off, slow);
    let arc = word(b, text.view_base_off);
    let start = word(b, text.view_start_off);
    let bytes = b.ins().iadd_imm_u(arc, text.arc_data_off as i64);
    let bytes = b.ins().iadd(bytes, start);
    let count = word(b, text.view_len_off);
    b.ins().jump(found, &[bytes.into(), count.into()]);

    b.switch_to_block(found);
    AsciiBytes { data, len }
}

pub(super) fn emit_join(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    join: usize,
    lhs: ValueId,
    rhs: ValueId,
) -> Result<Value, String> {
    let (left_tag, left) = boxed_parts(b, ctx, values, lhs)?;
    let (right_tag, right) = boxed_parts(b, ctx, values, rhs)?;
    let slow = b.create_block();
    let merge = b.create_block();
    let joined = b.append_block_param(merge, types::I128);

    for tag in [left_tag, right_tag] {
        let is_short = has_kind(b, tag, KIND_SSO);
        go_on_if(b, is_short, slow);
    }
    let left_len = short_len(b, left_tag);
    let right_len = short_len(b, right_tag);
    let len = b.ins().iadd(left_len, right_len);
    let fits = b
        .ins()
        .icmp_imm_u(IntCC::UnsignedLessThanOrEqual, len, SSO_MAX_LEN as i64);
    go_on_if(b, fits, slow);
    let shift = i64::from(SSO_TEXT_SHIFT);
    let mut texts = [(left, left_tag), (right, right_tag)].map(|(low, tag)| {
        let high = b.ins().ushr_imm_u(tag, shift);
        b.ins().iconcat(low, high)
    });
    let bits = b.ins().ishl_imm_u(left_len, 3);
    texts[1] = b.ins().ishl(texts[1], bits);
    let text = b.ins().bor(texts[0], texts[1]);
    let (low, high) = b.ins().isplit(text);
    let high = b.ins().ishl_imm_u(high, shift);
    let len = b.ins().ishl_imm_u(len, 8);
    let head = b.ins().bor_imm_u(len, KIND_SSO as i64);
    let tag = b.ins().bor(high, head);
    let short = b.ins().iconcat(tag, low);
    b.ins().jump(merge, &[short.into()]);

    b.switch_to_block(slow);
    let ectx = exec_ctx(ctx);
    call_checked(b, ctx, join, &[ectx, left_tag, left, right_tag, right])?;
    let long = load_native_result(b, ctx.helpers, ectx);
    b.ins().jump(merge, &[long.into()]);

    b.switch_to_block(merge);
    Ok(joined)
}

pub(super) fn emit_own(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
) -> Result<Value, String> {
    let (tag, payload) = boxed_parts(b, ctx, values, operand)?;
    let long = b.create_block();
    let merge = b.create_block();
    let owned = b.append_block_param(merge, types::I128);
    let short = b.ins().iconcat(tag, payload);
    let is_heap = has_kind(b, tag, KIND_HEAP);
    b.ins().brif(is_heap, long, &[], merge, &[short.into()]);

    b.switch_to_block(long);
    let ectx = exec_ctx(ctx);
    call_checked(b, ctx, ctx.helpers.str_own, &[ectx, tag, payload])?;
    let copied = load_native_result(b, ctx.helpers, ectx);
    b.ins().jump(merge, &[copied.into()]);

    b.switch_to_block(merge);
    Ok(owned)
}

pub(super) fn emit_length(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
) -> Result<Value, String> {
    let (tag, payload) = boxed_parts(b, ctx, values, operand)?;
    let long = b.create_block();
    let slow = cold_block(b);
    let merge = b.create_block();
    let length = b.append_block_param(merge, types::I64);

    let is_short = has_kind(b, tag, KIND_SSO);
    go_on_if(b, is_short, long);
    let high = b.ins().ushr_imm_u(tag, i64::from(SSO_TEXT_SHIFT));
    let mut count = short_len(b, tag);
    for word in [payload, high] {
        let inverted = b.ins().bnot(word);
        let shifted = b.ins().ishl_imm_u(inverted, 1);
        let lead_clear = b.ins().band(word, shifted);
        let continuation = b.ins().band_imm_u(lead_clear, SSO_HIGH_BITS as i64);
        let continuation = b.ins().popcnt(continuation);
        count = b.ins().isub(count, continuation);
    }
    b.ins().jump(merge, &[count.into()]);

    b.switch_to_block(long);
    let bytes = ascii_cell(b, ctx, (tag, payload), slow);
    b.ins().jump(merge, &[bytes.len.into()]);

    b.switch_to_block(slow);
    let ectx = exec_ctx(ctx);
    let counted = call_helper(b, ctx.cc, ctx.helpers.str_length, &[ectx, tag, payload]);
    b.ins().jump(merge, &[counted.into()]);

    b.switch_to_block(merge);
    Ok(length)
}

fn ascii_at(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    (tag, payload): (Value, Value),
    (at_tag, at): (Value, Value),
    outside: Block,
    slow: Block,
) -> Value {
    let found = b.create_block();
    let byte = b.append_block_param(found, types::I64);
    let is_int = has_kind(b, at_tag, KIND_INT);
    go_on_if(b, is_int, slow);

    let long = b.create_block();
    let is_short = has_kind(b, tag, KIND_SSO);
    go_on_if(b, is_short, long);
    let len = short_len(b, tag);
    let inside = b.ins().icmp(IntCC::UnsignedLessThan, at, len);
    go_on_if(b, inside, outside);
    let high = b.ins().ushr_imm_u(tag, i64::from(SSO_TEXT_SHIFT));
    let all = b.ins().bor(payload, high);
    let marks = b.ins().band_imm_u(all, SSO_HIGH_BITS as i64);
    let is_ascii = b.ins().icmp_imm_u(IntCC::Equal, marks, 0);
    go_on_if(b, is_ascii, slow);
    let bit = b.ins().ishl_imm_u(at, 3);
    let is_low = b.ins().icmp_imm_u(IntCC::UnsignedLessThan, at, 8);
    let word = b.ins().select(is_low, payload, high);
    let moved = b.ins().ushr(word, bit);
    let short = b.ins().band_imm_u(moved, 0xFF);
    b.ins().jump(found, &[short.into()]);

    b.switch_to_block(long);
    let bytes = ascii_cell(b, ctx, (tag, payload), slow);
    let inside = b.ins().icmp(IntCC::UnsignedLessThan, at, bytes.len);
    go_on_if(b, inside, outside);
    let address = b.ins().iadd(bytes.data, at);
    let read = b.ins().uload8(types::I64, TRUSTED, address, 0);
    b.ins().jump(found, &[read.into()]);

    b.switch_to_block(found);
    byte
}

pub(super) fn emit_char_code_at(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    text: (Value, Value),
    at: (Value, Value),
) -> Result<Value, String> {
    let ectx = ctx.frame_for("charCodeAt")?.exec_ctx;
    let slow = cold_block(b);
    let merge = b.create_block();
    let code = b.append_block_param(merge, types::I64);
    let byte = ascii_at(b, ctx, text, at, slow, slow);
    b.ins().jump(merge, &[byte.into()]);

    b.switch_to_block(slow);
    let read = call_checked_value(
        b,
        ctx,
        ctx.helpers.str_char_code_at,
        &[ectx, text.0, text.1, at.0, at.1],
    )?;
    b.ins().jump(merge, &[read.into()]);

    b.switch_to_block(merge);
    Ok(crate::clif::emit::box_int(b, code))
}

pub(super) fn emit_step(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    text: (Value, Value),
    offset: (Value, Value),
) -> Result<Value, String> {
    let ectx = ctx.frame_for("text step")?.exec_ctx;
    let slow = cold_block(b);
    let ended = b.create_block();
    let merge = b.create_block();
    let step = b.append_block_param(merge, types::I64);
    let byte = ascii_at(b, ctx, text, offset, ended, slow);
    let code = b.ins().ishl_imm_u(byte, i64::from(STEP_CODE_SHIFT));
    let one_wide = b.ins().bor_imm_u(code, 1);
    b.ins().jump(merge, &[one_wide.into()]);

    b.switch_to_block(ended);
    let end = b.ins().iconst(types::I64, STEP_END);
    b.ins().jump(merge, &[end.into()]);

    b.switch_to_block(slow);
    let read = call_helper(
        b,
        ctx.cc,
        ctx.helpers.str_step,
        &[ectx, text.0, text.1, offset.1],
    );
    b.ins().jump(merge, &[read.into()]);

    b.switch_to_block(merge);
    Ok(crate::clif::emit::box_int(b, step))
}

pub(super) fn emit_char_at(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    text: (Value, Value),
    at: (Value, Value),
) -> Result<Value, String> {
    let ectx = ctx.frame_for("text index")?.exec_ctx;
    let slow = cold_block(b);
    let merge = b.create_block();
    let letter = b.append_block_param(merge, types::I128);
    let byte = ascii_at(b, ctx, text, at, slow, slow);
    let one_byte = b
        .ins()
        .iconst(types::I64, VmValue::from_sso_bits(1, 0).raw_tag() as i64);
    let short = b.ins().iconcat(one_byte, byte);
    b.ins().jump(merge, &[short.into()]);

    b.switch_to_block(slow);
    call_checked(
        b,
        ctx,
        ctx.helpers.str_char_at,
        &[ectx, text.0, text.1, at.0, at.1],
    )?;
    let read = load_native_result(b, ctx.helpers, ectx);
    b.ins().jump(merge, &[read.into()]);

    b.switch_to_block(merge);
    Ok(letter)
}
