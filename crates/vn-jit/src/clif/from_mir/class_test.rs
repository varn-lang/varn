use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::cell::{
    CELL_KIND_INSTANCE, CELL_KIND_VARIANT, HEADER_BYTES, HEADER_KIND_OFF, INST_CELL_DATA_OFF,
};
use vn_types::ssa::ValueId;
use vn_types::vm_value::{KIND_ENUM, KIND_HEAP, KIND_MASK};

use super::super::emit::cold_block;
use super::{heap, Ctx};

pub(super) fn emit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    value: ValueId,
    class: ValueId,
) -> Result<Value, String> {
    let flags = MemFlagsData::trusted();
    let layout = ctx.helpers.instance_alloc;
    let (tag, cell) = heap::boxed_parts(b, ctx, values, value)?;
    let (class_tag, class_cell) = heap::boxed_parts(b, ctx, values, class)?;
    let done = b.create_block();
    b.append_block_param(done, types::I8);
    let walk = cold_block(b);

    if !ctx.holds_instance(value) {
        reach_the_instance(b, tag, cell, walk, done);
    }

    let wanted_low = b.ins().band_imm_u(class_tag, KIND_MASK as i64);
    let on_heap = b
        .ins()
        .icmp_imm_u(IntCC::Equal, wanted_low, KIND_HEAP as i64);
    let shaped = b.create_block();
    b.ins().brif(on_heap, shaped, &[], walk, &[]);

    b.switch_to_block(shaped);
    let kind = b
        .ins()
        .uload8(types::I64, flags, class_cell, HEADER_KIND_OFF as i32);
    let is_class = b
        .ins()
        .icmp_imm_u(IntCC::Equal, kind, layout.class_tag as i64);
    let known = b.create_block();
    b.ins().brif(is_class, known, &[], walk, &[]);

    b.switch_to_block(known);
    let wanted = b.ins().load(
        types::I64,
        flags,
        class_cell,
        (HEADER_BYTES + layout.class_ref_off) as i32,
    );
    let wanted_id = b
        .ins()
        .load(types::I32, flags, wanted, layout.class_id_off as i32);
    let held_id = b.ins().load(
        types::I32,
        flags,
        cell,
        (INST_CELL_DATA_OFF + vn_types::INST_CLASS_ID_OFF) as i32,
    );
    let same = b.ins().icmp(IntCC::Equal, held_id, wanted_id);
    let other = b.create_block();
    b.ins().brif(same, done, &[same.into()], other, &[]);

    b.switch_to_block(other);
    let extended = b
        .ins()
        .uload8(types::I64, flags, wanted, layout.class_extended_off as i32);
    b.ins().brif(extended, walk, &[], done, &[same.into()]);

    b.switch_to_block(walk);
    let answer = super::super::generic::boxed_compare(
        b,
        ctx.cc,
        ctx.helpers.type_test,
        ctx.exec_ctx,
        None,
        (tag, cell),
        (class_tag, class_cell),
    );
    let answer = b.ins().icmp_imm_u(IntCC::NotEqual, answer, 0);
    b.ins().jump(done, &[answer.into()]);

    b.switch_to_block(done);
    let holds = b.block_params(done)[0];
    Ok(b.ins().uextend(types::I64, holds))
}

fn reach_the_instance(b: &mut FunctionBuilder, tag: Value, cell: Value, walk: Block, done: Block) {
    let low = b.ins().band_imm_u(tag, KIND_MASK as i64);
    let on_heap = b.ins().icmp_imm_u(IntCC::Equal, low, KIND_HEAP as i64);
    let scalar = b.create_block();
    let boxed = b.create_block();
    b.ins().brif(on_heap, boxed, &[], scalar, &[]);

    b.switch_to_block(scalar);
    let variant = b.ins().icmp_imm_u(IntCC::Equal, low, KIND_ENUM as i64);
    b.ins().brif(variant, walk, &[], done, &[variant.into()]);

    b.switch_to_block(boxed);
    let kind = b.ins().uload8(
        types::I64,
        MemFlagsData::trusted(),
        cell,
        HEADER_KIND_OFF as i32,
    );
    let is_instance = b
        .ins()
        .icmp_imm_u(IntCC::Equal, kind, i64::from(CELL_KIND_INSTANCE));
    let instance = b.create_block();
    let foreign = b.create_block();
    b.ins().brif(is_instance, instance, &[], foreign, &[]);

    b.switch_to_block(foreign);
    let variant = b
        .ins()
        .icmp_imm_u(IntCC::Equal, kind, i64::from(CELL_KIND_VARIANT));
    b.ins().brif(variant, walk, &[], done, &[variant.into()]);

    b.switch_to_block(instance);
}
