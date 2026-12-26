use cranelift_codegen::ir::{
    condcodes::IntCC, types, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, Value,
};
use cranelift_frontend::FunctionBuilder;
use vn_types::ssa::{SsaUpvalue, SsaVar};
use vn_types::UpvalueSource;

use crate::clif::emit::{cold_block, HEAP_KIND, KIND_MASK};

use super::{heap, home_load, home_store, Ctx};
use vn_types::ssa::ValueId;

fn captured_reg(ctx: &Ctx<'_>, var: SsaVar) -> Result<u32, String> {
    ctx.frame_for("closure op")?
        .base
        .ok_or(super::NEEDS_ACTIVATION)?;
    ctx.mir
        .captured_reg(var)
        .ok_or_else(|| format!("from_mir: captured variable {var:?} has no register"))
}

pub(super) fn emit_make_closure(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    proto: u32,
    upvalues: &[SsaUpvalue],
) -> Result<Value, String> {
    let frame = ctx.frame_for("closure op")?;
    let words = upvalues
        .iter()
        .map(|src| {
            Ok(match src {
                SsaUpvalue::Captured(var) => {
                    UpvalueSource::Local(captured_reg(ctx, *var)?).to_word()
                }
                SsaUpvalue::Inherited(idx) => UpvalueSource::Inherited(*idx).to_word(),
            })
        })
        .collect::<Result<Vec<u64>, String>>()?;
    let descs = if words.is_empty() {
        b.ins().iconst(types::I64, 0)
    } else {
        let slot = b.create_sized_stack_slot(StackSlotData::new(
            StackSlotKind::ExplicitSlot,
            (words.len() * 8) as u32,
            3,
        ));
        let addr = b.ins().stack_addr(types::I64, slot, 0);
        for (i, w) in words.iter().enumerate() {
            let w = b.ins().iconst(types::I64, *w as i64);
            b.ins().store(
                cranelift_codegen::ir::MemFlagsData::trusted(),
                w,
                addr,
                (i * 8) as i32,
            );
        }
        addr
    };
    let base = match frame.base {
        Some(base) => base,
        None => b.ins().iconst(types::I64, 0),
    };
    let proto_v = b.ins().iconst(types::I64, i64::from(proto));
    let count = b.ins().iconst(types::I64, words.len() as i64);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.make_closure_window,
        &[frame.exec_ctx, frame.closure, base, proto_v, descs, count],
    )?;
    Ok(crate::clif::emit::load_native_result(
        b,
        ctx.helpers,
        frame.exec_ctx,
    ))
}

pub(super) fn emit_load_captured(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    var: SsaVar,
) -> Result<Value, String> {
    home_load(b, ctx, captured_reg(ctx, var)?)
}

pub(super) fn emit_store_captured(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    var: SsaVar,
    value: ValueId,
) -> Result<(), String> {
    let boxed = heap::boxed_value(b, ctx, values, value)?;
    home_store(b, ctx, captured_reg(ctx, var)?, boxed)
}

pub(super) fn closure_in(b: &mut FunctionBuilder, ctx: &Ctx<'_>, cell: Value) -> Value {
    let lay = &ctx.helpers.call_layout;
    let control = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        cell,
        lay.closure_payload_off as i32,
    );
    b.ins().iadd_imm_u(control, lay.rc_value_off as i64)
}

fn holder(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    of: Option<ValueId>,
) -> Result<Value, String> {
    let Some(of) = of else {
        return Ok(ctx.running.value(b, ctx.exec_ctx));
    };
    let (_, cell) = heap::boxed_parts(b, ctx, values, of)?;
    Ok(closure_in(b, ctx, cell))
}

pub(super) fn emit_closure_function(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
) -> Result<Value, String> {
    let lay = &ctx.helpers.call_layout;
    let flags = MemFlagsData::trusted();
    let globals_off = ctx.helpers.closure_globals_offset as i32;
    let (tag, cell) = heap::boxed_parts(b, ctx, values, operand)?;
    let done = b.create_block();
    let function = b.append_block_param(done, types::I64);
    let foreign = i64::from(vn_types::ssa::NOT_OF_THIS_MODULE);
    let none = b.ins().iconst(types::I64, foreign);

    let kind = b.ins().band_imm_u(tag, KIND_MASK);
    let is_heap = b.ins().icmp_imm_u(IntCC::Equal, kind, HEAP_KIND);
    let on_heap = b.create_block();
    b.ins().brif(is_heap, on_heap, &[], done, &[none.into()]);

    b.switch_to_block(on_heap);
    let kind_off = ctx.helpers.array_layout.kind_off as i32;
    let cell_kind = b.ins().uload8(types::I64, flags, cell, kind_off);
    let is_closure = b
        .ins()
        .icmp_imm_u(IntCC::Equal, cell_kind, lay.closure_tag as i64);
    let found = b.create_block();
    b.ins().brif(is_closure, found, &[], done, &[none.into()]);

    b.switch_to_block(found);
    let closure = closure_in(b, ctx, cell);
    let running = ctx.running.value(b, ctx.exec_ctx);
    let its = b.ins().load(types::I64, flags, closure, globals_off);
    let ours = b.ins().load(types::I64, flags, running, globals_off);
    let proto = b
        .ins()
        .load(types::I64, flags, closure, lay.closure_proto_off as i32);
    let function_off = (lay.rc_value_off + lay.proto_function_off) as i32;
    let own = b.ins().sload32(flags, proto, function_off);
    let same = b.ins().icmp(IntCC::Equal, its, ours);
    let id = b.ins().select(same, own, none);
    b.ins().jump(done, &[id.into()]);

    b.switch_to_block(done);
    Ok(function)
}

fn captured_cell(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    closure: Value,
    index: u32,
) -> (Value, Value) {
    let lay = &ctx.helpers.call_layout;
    let flags = MemFlagsData::trusted();
    let cells = b
        .ins()
        .load(types::I64, flags, closure, lay.closure_upvalues_off as i32);
    let cell = b.ins().load(types::I64, flags, cells, (index as i32) * 8);
    let open = b
        .ins()
        .uload8(types::I64, flags, cell, lay.upvalue_open_off as i32);
    (cell, open)
}

pub(super) fn emit_load_upvalue(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    of: Option<ValueId>,
    index: u32,
) -> Result<Value, String> {
    let closure = holder(b, ctx, values, of)?;
    let (cell, open) = captured_cell(b, ctx, closure, index);
    let shared = cold_block(b);
    let closed = b.create_block();
    let merge = b.create_block();
    let held = b.append_block_param(merge, types::I128);
    b.ins().brif(open, shared, &[], closed, &[]);

    b.switch_to_block(closed);
    let value_off = ctx.helpers.call_layout.upvalue_value_off as i32;
    let value = b
        .ins()
        .load(types::I128, MemFlagsData::trusted(), cell, value_off);
    b.ins().jump(merge, &[value.into()]);

    b.switch_to_block(shared);
    let at = b.ins().iconst(types::I64, i64::from(index));
    let given = [ctx.exec_ctx, closure, at];
    crate::clif::emit::call_helper_void(b, ctx.cc, ctx.helpers.load_upvalue, &given);
    let value = crate::clif::emit::load_native_result(b, ctx.helpers, ctx.exec_ctx);
    b.ins().jump(merge, &[value.into()]);

    b.switch_to_block(merge);
    Ok(held)
}

pub(super) fn emit_store_upvalue(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    of: Option<ValueId>,
    index: u32,
    value: ValueId,
) -> Result<(), String> {
    let boxed = heap::boxed_value(b, ctx, values, value)?;
    let closure = holder(b, ctx, values, of)?;
    let (cell, open) = captured_cell(b, ctx, closure, index);
    let alone = b.ins().icmp_imm_u(IntCC::Equal, open, 0);
    let direct = if super::store::is_heap(ctx.mir.value_ty(value)) {
        let free = crate::clif::emit::is_past_the_barrier(b, cell, &ctx.helpers.array_layout);
        b.ins().band(alone, free)
    } else {
        alone
    };
    let through = cold_block(b);
    let closed = b.create_block();
    let done = b.create_block();
    b.ins().brif(direct, closed, &[], through, &[]);

    b.switch_to_block(closed);
    let value_off = ctx.helpers.call_layout.upvalue_value_off as i32;
    b.ins()
        .store(MemFlagsData::trusted(), boxed, cell, value_off);
    b.ins().jump(done, &[]);

    b.switch_to_block(through);
    let (tag, payload) = b.ins().isplit(boxed);
    let at = b.ins().iconst(types::I64, i64::from(index));
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.store_upvalue,
        &[ctx.exec_ctx, closure, at, tag, payload],
    )?;
    b.ins().jump(done, &[]);

    b.switch_to_block(done);
    Ok(())
}

pub(super) fn emit_close_upvalues(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    vars: &[SsaVar],
) -> Result<(), String> {
    let frame = ctx.frame_for("closure op")?;
    let lowest = vars
        .iter()
        .map(|v| captured_reg(ctx, *v))
        .collect::<Result<Vec<u32>, String>>()?
        .into_iter()
        .min()
        .ok_or("from_mir: closing no upvalues")?;
    let lowest = b.ins().iconst(types::I64, i64::from(lowest));
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.close_upvalue,
        &[frame.exec_ctx, lowest],
    )?;
    Ok(())
}
