use super::heap::boxed_parts;
use super::{new_cell, Ctx};
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder};
use cranelift_frontend::FunctionBuilder;
use vn_types::cell;
use vn_types::ssa::ValueId;
use vn_types::value::{INST_CLASS_ID_OFF, INST_PAYLOAD_OFF};

const PAYLOAD: usize = cell::INST_CELL_DATA_OFF + INST_PAYLOAD_OFF;

pub(super) fn emit_alloc_instance(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<cranelift_codegen::ir::Value>],
    class: ValueId,
    payload_size: u32,
) -> Result<cranelift_codegen::ir::Value, String> {
    let layout = &ctx.helpers.instance_alloc;
    let flags = cranelift_codegen::ir::MemFlagsData::trusted();
    let (_, class_cell) = boxed_parts(b, ctx, values, class)?;
    let tag = b
        .ins()
        .load(types::I8, flags, class_cell, cell::HEADER_BYTES as i32);
    let not_a_class = b
        .ins()
        .icmp_imm_u(IntCC::NotEqual, tag, layout.class_tag as i64);
    let class_ref = b.ins().load(
        types::I64,
        flags,
        class_cell,
        (cell::HEADER_BYTES + layout.class_ref_off) as i32,
    );
    let class_id = b
        .ins()
        .load(types::I32, flags, class_ref, layout.class_id_off as i32);
    let bytes = cell::HEADER_BYTES + cell::instance_colocated_body_bytes(payload_size);
    new_cell::emit(
        b,
        ctx,
        bytes,
        Some(not_a_class),
        |b, new| {
            new.stamp_header(b, cell::CELL_KIND_INSTANCE, 0);
            let class_id = b.ins().uextend(types::I64, class_id);
            let size = b.ins().iconst(types::I64, i64::from(payload_size) << 32);
            let head = b.ins().bor(class_id, size);
            let head_off = cell::INST_CELL_DATA_OFF + INST_CLASS_ID_OFF;
            b.ins().store(flags, head, new.at, head_off as i32);
            new_cell::zero_fill(b, new.at, PAYLOAD, PAYLOAD + payload_size as usize);
            Ok(())
        },
        |b| emit_alloc_instance_slow(b, ctx, values, class),
    )
}

pub(super) fn emit_alloc_instance_slow(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<cranelift_codegen::ir::Value>],
    class: ValueId,
) -> Result<cranelift_codegen::ir::Value, String> {
    let frame = ctx.frame_for("AllocInstance")?;
    let (ct, cp) = boxed_parts(b, ctx, values, class)?;
    let ectx = frame.exec_ctx;
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.alloc_instance,
        &[ectx, ct, cp],
    )?;
    Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx))
}
