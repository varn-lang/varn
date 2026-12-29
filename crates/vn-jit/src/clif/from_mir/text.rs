use crate::clif::emit::{call_helper, cold_block, load_native_result};
use cranelift_codegen::ir::{
    condcodes::IntCC, types, Block, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, Value,
};
use cranelift_frontend::FunctionBuilder;
use vn_core::char_step::{STEP_CODE_SHIFT, STEP_END};
use vn_types::mir::TextRead;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;
use vn_types::vm_value::{
    KIND_HEAP, KIND_INT, KIND_MASK, KIND_SSO, SSO_HIGH_BITS, SSO_MAX_LEN, SSO_TEXT_SHIFT,
};
use vn_types::VmValue;

use super::exceptions::{call_checked, call_checked_value};
use super::heap::{boxed_parts, exec_ctx};
use super::{load_value, Ctx, Out};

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
        let is_ascii = b
            .ins()
            .icmp_imm_u(IntCC::Equal, flag, text.ascii_yes as i64);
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

pub(super) struct TextBytes {
    pub data: Value,
    pub len: Value,
    pub known: Value,
}

pub(super) fn open(b: &mut FunctionBuilder, ctx: &Ctx<'_>, text: Value) -> TextBytes {
    let (tag, payload) = b.ins().isplit(text);
    let unknown = cold_block(b);
    let long = b.create_block();
    let opened = b.create_block();
    let [data, len, known] = [(); 3].map(|()| b.append_block_param(opened, types::I64));
    let yes = b.ins().iconst(types::I64, 1);

    let is_short = has_kind(b, tag, KIND_SSO);
    go_on_if(b, is_short, long);
    let count = short_len(b, tag);
    let high = b.ins().ushr_imm_u(tag, i64::from(SSO_TEXT_SHIFT));
    let slot = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 16, 3));
    b.ins().stack_store(types::I64, payload, slot, 0);
    b.ins().stack_store(types::I64, high, slot, 8);
    let bytes = b.ins().stack_addr(types::I64, slot, 0);
    let all = b.ins().bor(payload, high);
    let marks = b.ins().band_imm_u(all, SSO_HIGH_BITS as i64);
    let is_ascii = b.ins().icmp_imm_u(IntCC::Equal, marks, 0);
    let is_ascii = b.ins().uextend(types::I64, is_ascii);
    let none = b.ins().iconst(types::I64, 0);
    let count = b.ins().select(is_ascii, count, none);
    b.ins()
        .jump(opened, &[bytes.into(), count.into(), is_ascii.into()]);

    b.switch_to_block(long);
    let held = ascii_cell(b, ctx, (tag, payload), unknown);
    b.ins()
        .jump(opened, &[held.data.into(), held.len.into(), yes.into()]);

    b.switch_to_block(unknown);
    let out = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 3));
    let out_at = b.ins().stack_addr(types::I64, out, 0);
    let ectx = exec_ctx(ctx);
    let bytes = call_helper(
        b,
        ctx.cc,
        ctx.helpers.str_ascii_bytes,
        &[ectx, tag, payload, out_at],
    );
    let count = b.ins().stack_load(types::I64, types::I64, out, 0);
    let is_ascii = b.ins().icmp_imm_u(IntCC::NotEqual, bytes, 0);
    let is_ascii = b.ins().uextend(types::I64, is_ascii);
    b.ins()
        .jump(opened, &[bytes.into(), count.into(), is_ascii.into()]);

    b.switch_to_block(opened);
    TextBytes { data, len, known }
}

#[derive(Clone, Copy)]
pub(super) struct Access {
    pub view: ValueId,
    pub text: ValueId,
    pub index: ValueId,
    pub read: TextRead,
}

pub(super) fn emit_load(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    access: Access,
    dest: Option<ValueId>,
) -> Result<Out, String> {
    let view = ctx
        .views
        .element(access.view)
        .ok_or("from_mir: text read without view")?;
    let at = load_value(b, ctx, values, access.index)?;
    let missed = cold_block(b);
    let merge = b.create_block();
    let ty = match access.read {
        TextRead::Code | TextRead::Step => types::I64,
        TextRead::Letter => types::I128,
    };
    let result = b.append_block_param(merge, ty);

    let len = b.use_var(view.len);
    let inside = b.ins().icmp(IntCC::UnsignedLessThan, at, len);
    go_on_if(b, inside, missed);
    let data = b.use_var(view.data);
    let address = b.ins().iadd(data, at);
    let byte = b.ins().uload8(types::I64, TRUSTED, address, 0);
    let found = match access.read {
        TextRead::Code => byte,
        TextRead::Step => {
            let code = b.ins().ishl_imm_u(byte, i64::from(STEP_CODE_SHIFT));
            b.ins().bor_imm_u(code, 1)
        }
        TextRead::Letter => {
            let one_byte = VmValue::from_sso_bits(1, 0).raw_tag() as i64;
            let one_byte = b.ins().iconst(types::I64, one_byte);
            b.ins().iconcat(one_byte, byte)
        }
    };
    b.ins().jump(merge, &[found.into()]);

    b.switch_to_block(missed);
    let ectx = exec_ctx(ctx);
    let (tag, payload) = boxed_parts(b, ctx, values, access.text)?;
    let int_tag = b.ins().iconst(types::I64, KIND_INT as i64);
    let read = match access.read {
        TextRead::Code => call_checked_value(
            b,
            ctx,
            ctx.helpers.str_char_code_at,
            &[ectx, tag, payload, int_tag, at],
        )?,
        TextRead::Step => {
            let known = b.use_var(view.disc);
            let ended = b.create_block();
            let through = b.create_block();
            b.ins().brif(known, ended, &[], through, &[]);
            b.switch_to_block(ended);
            let end = b.ins().iconst(types::I64, STEP_END);
            b.ins().jump(merge, &[end.into()]);
            b.switch_to_block(through);
            call_helper(b, ctx.cc, ctx.helpers.str_step, &[ectx, tag, payload, at])
        }
        TextRead::Letter => {
            call_checked(
                b,
                ctx,
                ctx.helpers.str_char_at,
                &[ectx, tag, payload, int_tag, at],
            )?;
            load_native_result(b, ctx.helpers, ectx)
        }
    };
    b.ins().jump(merge, &[read.into()]);

    b.switch_to_block(merge);
    super::store::drop_home_addrs(ctx);
    Ok(match access.read {
        TextRead::Letter => Out::Boxed(result),
        TextRead::Code | TextRead::Step => {
            if dest.is_some_and(|dest| ctx.mir.value_ty(dest) == SlotKind::Int) {
                Out::Native(result)
            } else {
                Out::Boxed(crate::clif::emit::box_int(b, result))
            }
        }
    })
}
