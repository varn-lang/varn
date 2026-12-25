use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::{heap, Ctx};
use super::table_probe::{emit_probe, Outcomes};
use crate::clif::emit::{
    box_bool, box_found_index, box_int, box_null, call_helper, call_helper_void,
};
use vn_core::op_id::KnownOp;
use vn_types::ssa::ValueId;
use vn_types::value::{TableLayout, ValueMap, ValueSet};
use vn_types::VmValue;

enum Read {
    Length(usize),
    Contains(usize, TableLayout),
    Position(usize),
    Present(usize),
}

fn read_of(ctx: &Ctx<'_>, op_id: u64) -> Option<Read> {
    [
        (KnownOp::MapSize, Read::Length(ValueMap::LEN_OFF)),
        (KnownOp::SetSize, Read::Length(ValueSet::LEN_OFF)),
        (
            KnownOp::MapHas,
            Read::Contains(ctx.helpers.map_has, ValueMap::LAYOUT),
        ),
        (
            KnownOp::SetHas,
            Read::Contains(ctx.helpers.set_has, ValueSet::LAYOUT),
        ),
        (
            KnownOp::ArrayIndexOf,
            Read::Position(ctx.helpers.array_index_of),
        ),
        (
            KnownOp::ArrayIncludes,
            Read::Present(ctx.helpers.array_index_of),
        ),
    ]
    .into_iter()
    .find(|(op, _)| op.id() == op_id)
    .map(|(_, read)| read)
}

pub(super) fn emit_read(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    args: &[ValueId],
    op_id: u64,
) -> Result<Option<Value>, String> {
    let Some(read) = read_of(ctx, op_id) else {
        return Ok(None);
    };
    let (_, cell) = heap::boxed_parts(b, ctx, values, object)?;
    let exec_ctx = heap::exec_ctx(ctx);
    Ok(match (read, args) {
        (Read::Length(offset), []) => {
            let flags = MemFlagsData::trusted();
            let payload_off = ctx.helpers.array_layout.payload_off as i32;
            let table = b.ins().load(types::I64, flags, cell, payload_off);
            let len = b.ins().uload32(flags, table, offset as i32);
            Some(box_int(b, len))
        }
        (Read::Contains(helper, layout), [key]) => {
            let (tag, payload) = heap::boxed_parts(b, ctx, values, *key)?;
            let to = Outcomes::new(b);
            let done = b.create_block();
            let answer = b.append_block_param(done, types::I64);
            let kind = ctx.mir.value_ty(*key);
            emit_probe(b, ctx, cell, kind, (tag, payload), layout, &to);
            b.switch_to_block(to.found);
            let yes = b.ins().iconst(types::I64, 1);
            b.ins().jump(done, &[yes.into()]);
            b.switch_to_block(to.absent);
            let no = b.ins().iconst(types::I64, 0);
            b.ins().jump(done, &[no.into()]);
            b.switch_to_block(to.undecided);
            let asked = call_helper(b, ctx.cc, helper, &[exec_ctx, cell, tag, payload]);
            b.ins().jump(done, &[asked.into()]);
            b.switch_to_block(done);
            Some(box_bool(b, answer))
        }
        (Read::Position(helper), [item]) => {
            let (tag, payload) = heap::boxed_parts(b, ctx, values, *item)?;
            let at = call_helper(b, ctx.cc, helper, &[exec_ctx, cell, tag, payload]);
            Some(box_found_index(b, at))
        }
        (Read::Present(helper), [item]) => {
            let (tag, payload) = heap::boxed_parts(b, ctx, values, *item)?;
            let at = call_helper(b, ctx.cc, helper, &[exec_ctx, cell, tag, payload]);
            let found = b.ins().icmp_imm_s(IntCC::SignedGreaterThanOrEqual, at, 0);
            Some(box_bool(b, found))
        }
        (
            Read::Length(_) | Read::Contains(..) | Read::Position(_) | Read::Present(_),
            [] | [_, ..],
        ) => None,
    })
}

pub(in crate::clif::from_mir) fn emit_map_get(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    map: ValueId,
    key: ValueId,
) -> Result<Value, String> {
    let (_, cell) = heap::boxed_parts(b, ctx, values, map)?;
    let (tag, payload) = heap::boxed_parts(b, ctx, values, key)?;
    let exec_ctx = heap::exec_ctx(ctx);
    let to = Outcomes::new(b);
    let done = b.create_block();
    let value = b.append_block_param(done, types::I128);
    let kind = ctx.mir.value_ty(key);
    emit_probe(b, ctx, cell, kind, (tag, payload), ValueMap::LAYOUT, &to);
    b.switch_to_block(to.found);
    let entry = b.block_params(to.found)[0];
    let flags = MemFlagsData::trusted();
    let held = (ValueMap::ENTRY_VALUE_OFF + VmValue::TAG_OFF) as i32;
    let held = b.ins().load(types::I128, flags, entry, held);
    b.ins().jump(done, &[held.into()]);
    b.switch_to_block(to.absent);
    let null = box_null(b);
    b.ins().jump(done, &[null.into()]);
    b.switch_to_block(to.undecided);
    call_helper_void(
        b,
        ctx.cc,
        ctx.helpers.map_get,
        &[exec_ctx, cell, tag, payload],
    );
    let asked = crate::clif::emit::load_native_result(b, ctx.helpers, exec_ctx);
    b.ins().jump(done, &[asked.into()]);
    b.switch_to_block(done);
    Ok(value)
}
