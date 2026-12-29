use cranelift_codegen::ir::{types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::ssa::ValueId;

use crate::clif::emit::call_helper_void;
use crate::clif::from_mir::heap::boxed_value;
use crate::clif::from_mir::store::{load_value, Out};
use crate::clif::from_mir::Ctx;

const SLOT_BYTES: i32 = std::mem::size_of::<vn_types::VmValue>() as i32;

type Emitted = Result<Option<Option<Out>>, String>;

pub(super) fn frame(b: &mut FunctionBuilder, ctx: &Ctx<'_>) -> Emitted {
    let layout = &ctx.helpers.generator_layout;
    let flags = MemFlagsData::trusted();
    let running = b
        .ins()
        .load(types::I64, flags, ctx.exec_ctx, layout.running_off as i32);
    let slots = b
        .ins()
        .load(types::I64, flags, running, layout.slots_off as i32);
    Ok(Some(Some(Out::Native(slots))))
}

pub(super) fn load(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    frame: ValueId,
    slot: u16,
) -> Emitted {
    let slots = load_value(b, ctx, values, frame)?;
    let boxed = b.ins().load(
        types::I128,
        MemFlagsData::trusted(),
        slots,
        i32::from(slot) * SLOT_BYTES,
    );
    Ok(Some(Some(Out::Trusted(boxed))))
}

pub(super) fn store(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    frame: ValueId,
    slot: u16,
    value: ValueId,
) -> Emitted {
    let slots = load_value(b, ctx, values, frame)?;
    let boxed = boxed_value(b, ctx, values, value)?;
    b.ins().store(
        MemFlagsData::trusted(),
        boxed,
        slots,
        i32::from(slot) * SLOT_BYTES,
    );
    Ok(Some(None))
}

pub(super) fn save(b: &mut FunctionBuilder, ctx: &Ctx<'_>) -> Emitted {
    call_helper_void(b, ctx.cc, ctx.helpers.generator_save, &[ctx.exec_ctx]);
    Ok(Some(None))
}

pub(super) fn restore(b: &mut FunctionBuilder, ctx: &Ctx<'_>) -> Emitted {
    call_helper_void(b, ctx.cc, ctx.helpers.generator_restore, &[ctx.exec_ctx]);
    crate::clif::from_mir::exceptions::check_error_branch(b, ctx)?;
    Ok(Some(None))
}
