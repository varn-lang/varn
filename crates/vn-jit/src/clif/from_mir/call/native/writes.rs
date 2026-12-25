use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::{heap, Ctx};
use super::table_probe::{emit_probe, Outcomes};
use crate::clif::emit::{box_null, call_helper_void};
use vn_core::op_id::KnownOp;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;
use vn_types::value::ValueMap;
use vn_types::VmValue;

pub(super) fn emit_write(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    args: &[ValueId],
    op_id: u64,
) -> Result<Option<Value>, String> {
    if op_id == KnownOp::MapSet.id()
        && let [key, value] = args
    {
        emit_map_set(b, ctx, values, object, *key, *value)?;
        return Ok(Some(box_null(b)));
    }
    if op_id == KnownOp::SetAdd.id()
        && let [item] = args
    {
        let (_, cell) = heap::boxed_parts(b, ctx, values, object)?;
        let (tag, payload) = heap::boxed_parts(b, ctx, values, *item)?;
        let exec_ctx = heap::exec_ctx(ctx);
        let given = [exec_ctx, cell, tag, payload];
        call_helper_void(b, ctx.cc, ctx.helpers.set_add, &given);
        return Ok(Some(box_null(b)));
    }
    Ok(None)
}

pub(in crate::clif::from_mir) fn emit_map_set(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    map: ValueId,
    key: ValueId,
    value: ValueId,
) -> Result<(), String> {
    let (_, cell) = heap::boxed_parts(b, ctx, values, map)?;
    let key_kind = ctx.mir.value_ty(key);
    let (key_tag, key) = heap::boxed_parts(b, ctx, values, key)?;
    let value_kind = ctx.mir.value_ty(value);
    let (value_tag, value) = heap::boxed_parts(b, ctx, values, value)?;
    let general = b.create_block();
    let done = b.create_block();
    if holds_no_reference(value_kind) {
        let to = Outcomes::new(b);
        let layout = ValueMap::LAYOUT;
        emit_probe(b, ctx, cell, key_kind, (key_tag, key), layout, &to);
        b.switch_to_block(to.absent);
        b.ins().jump(general, &[]);
        b.switch_to_block(to.undecided);
        b.ins().jump(general, &[]);
        b.switch_to_block(to.found);
        let entry = b.block_params(to.found)[0];
        emit_overwrite(b, entry, (value_tag, value), general, done);
    } else {
        b.ins().jump(general, &[]);
    }
    b.switch_to_block(general);
    let exec_ctx = heap::exec_ctx(ctx);
    let given = [exec_ctx, cell, key_tag, value_tag, key, value];
    call_helper_void(b, ctx.cc, ctx.helpers.map_set, &given);
    b.ins().jump(done, &[]);
    b.switch_to_block(done);
    Ok(())
}

fn holds_no_reference(kind: SlotKind) -> bool {
    match kind {
        SlotKind::Int
        | SlotKind::U64
        | SlotKind::Float
        | SlotKind::F32
        | SlotKind::Bool
        | SlotKind::Char => true,
        SlotKind::Variant | SlotKind::Str | SlotKind::Ref | SlotKind::Dynamic => false,
    }
}

fn emit_overwrite(
    b: &mut FunctionBuilder,
    entry: Value,
    (tag, payload): (Value, Value),
    differs: Block,
    done: Block,
) {
    let flags = MemFlagsData::trusted();
    let tag_off = (ValueMap::ENTRY_VALUE_OFF + VmValue::TAG_OFF) as i32;
    let payload_off = (ValueMap::ENTRY_VALUE_OFF + VmValue::PAYLOAD_OFF) as i32;
    let held = b.ins().load(types::I64, flags, entry, tag_off);
    let same = b.ins().icmp(IntCC::Equal, held, tag);
    let write = b.create_block();
    b.ins().brif(same, write, &[], differs, &[]);
    b.switch_to_block(write);
    b.ins().store(flags, payload, entry, payload_off);
    b.ins().jump(done, &[]);
}
