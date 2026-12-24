use super::heap::{boxed_parts, boxed_value};
use super::{new_cell, Ctx};
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::cell::{CELL_KIND_VARIANT, HEADER_BYTES};
use vn_types::ssa::ValueId;
use vn_types::value::{
    VariantData, VARIANT_CLASS_ID_OFF, VARIANT_DEF_OFF, VARIANT_LEN_OFF, VARIANT_SLOTS_OFF,
};
use vn_types::vm_value::KIND_HEAP;

const HEAD_PAIR: usize = HEADER_BYTES + VARIANT_CLASS_ID_OFF;
const _: () = assert!(VARIANT_LEN_OFF == VARIANT_CLASS_ID_OFF + 4);

fn slot_off(slot: usize) -> i32 {
    (HEADER_BYTES + VARIANT_SLOTS_OFF + slot * std::mem::size_of::<vn_types::VmValue>()) as i32
}

pub(super) fn emit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    template: ValueId,
    shared: usize,
    payload: &[ValueId],
) -> Result<Value, String> {
    let flags = MemFlagsData::trusted();
    let vals: Vec<Value> = payload
        .iter()
        .map(|v| boxed_value(b, ctx, values, *v))
        .collect::<Result<_, _>>()?;
    let (tag, model) = boxed_parts(b, ctx, values, template)?;
    let undefined = b.ins().icmp_imm_u(IntCC::NotEqual, tag, KIND_HEAP as i64);
    let bytes = HEADER_BYTES + VariantData::bytes_for(shared + vals.len());
    new_cell::emit(
        b,
        ctx,
        bytes,
        Some(undefined),
        |b, new| {
            new.stamp_header(b, CELL_KIND_VARIANT, 0);
            for off in [HEADER_BYTES + VARIANT_DEF_OFF, HEAD_PAIR] {
                let word = b.ins().load(types::I64, flags, model, off as i32);
                b.ins().store(flags, word, new.at, off as i32);
            }
            for slot in 0..shared {
                let value = b.ins().load(types::I128, flags, model, slot_off(slot));
                b.ins().store(flags, value, new.at, slot_off(slot));
            }
            for (at, value) in vals.iter().enumerate() {
                b.ins().store(flags, *value, new.at, slot_off(shared + at));
            }
            Ok(())
        },
        |b| {
            super::heap::emit_window_boxed(
                b,
                ctx,
                ctx.helpers.new_variant_window,
                &vals,
                vals.len(),
                &[tag, model],
            )
        },
    )
}
