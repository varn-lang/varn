use cranelift_codegen::ir::{types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::Ctx;

const SLOT_BYTES: i32 = 16;

fn slot_offset(slot: u32) -> Result<i32, String> {
    i32::try_from(slot)
        .ok()
        .and_then(|slot| slot.checked_mul(SLOT_BYTES))
        .ok_or_else(|| "global slot out of range".to_string())
}

fn module_slots(b: &mut FunctionBuilder, ctx: &Ctx<'_>) -> Value {
    let closure = ctx.running.value(b, ctx.exec_ctx);
    b.ins().load(
        types::I64,
        MemFlagsData::trusted()
            .with_readonly(true)
            .with_can_move(true),
        closure,
        ctx.helpers.closure_globals_offset as i32,
    )
}

pub(super) fn emit_load(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    slot: u32,
) -> Result<Value, String> {
    let slots = module_slots(b, ctx);
    let offset = slot_offset(slot)?;
    Ok(b.ins()
        .load(types::I128, MemFlagsData::trusted(), slots, offset))
}

pub(super) fn emit_store(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    slot: u32,
    value: Value,
) -> Result<(), String> {
    let slots = module_slots(b, ctx);
    let offset = slot_offset(slot)?;
    b.ins().store(MemFlagsData::trusted(), value, slots, offset);
    Ok(())
}

pub(super) fn emit_native_load(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    slot: u32,
) -> Result<Value, String> {
    let frame = ctx.frame_for("global access")?;
    let helpers = ctx.helpers;
    let store = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        frame.exec_ctx,
        helpers.globals_offset as i32,
    );
    let values = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        store,
        helpers.globals_store_offset as i32,
    );
    let offset = slot_offset(slot)?;
    Ok(b.ins()
        .load(types::I128, MemFlagsData::trusted(), values, offset))
}
