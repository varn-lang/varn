use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::{heap, Ctx};
use crate::clif::emit::{box_bool, box_found_index, box_int, call_helper, call_helper_void};
use vn_core::op_id::KnownOp;
use vn_types::ssa::ValueId;
use vn_types::value::{ValueMap, ValueSet};

enum Read {
    Length(usize),
    Contains(usize),
    Position(usize),
    Present(usize),
}

fn read_of(ctx: &Ctx<'_>, op_id: u64) -> Option<Read> {
    [
        (KnownOp::MapSize, Read::Length(ValueMap::LEN_OFF)),
        (KnownOp::SetSize, Read::Length(ValueSet::LEN_OFF)),
        (KnownOp::MapHas, Read::Contains(ctx.helpers.map_has)),
        (KnownOp::SetHas, Read::Contains(ctx.helpers.set_has)),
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
        (Read::Contains(helper), [key]) => {
            let (tag, payload) = heap::boxed_parts(b, ctx, values, *key)?;
            let found = call_helper(b, ctx.cc, helper, &[exec_ctx, cell, tag, payload]);
            Some(box_bool(b, found))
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
            Read::Length(_) | Read::Contains(_) | Read::Position(_) | Read::Present(_),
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
    call_helper_void(
        b,
        ctx.cc,
        ctx.helpers.map_get,
        &[exec_ctx, cell, tag, payload],
    );
    Ok(crate::clif::emit::load_native_result(
        b,
        ctx.helpers,
        exec_ctx,
    ))
}
