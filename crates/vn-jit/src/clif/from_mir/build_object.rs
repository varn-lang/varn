use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::heap::{boxed_value, exec_ctx};
use super::{new_cell, Ctx};
use vn_types::ssa::ValueId;

fn shape_index(ctx: &Ctx<'_>, pairs: &[(std::sync::Arc<str>, ValueId)]) -> Result<usize, String> {
    let idx = ctx
        .proto
        .chunk
        .constants
        .iter()
        .position(|e| match e {
            vn_types::PoolEntry::Shape(k) => {
                k.len() == pairs.len()
                    && k.iter()
                        .zip(pairs)
                        .all(|(a, (b, _))| a.as_ref() == b.as_ref())
            }
            vn_types::PoolEntry::Literal(_)
            | vn_types::PoolEntry::Function(_)
            | vn_types::PoolEntry::Layout(_)
            | vn_types::PoolEntry::Variant(_) => false,
        })
        .ok_or("from_mir: object shape not in pool")?;
    ctx.proto
        .resolved_shape(idx)
        .ok_or("from_mir: unresolved object shape")?;
    Ok(idx)
}

pub(super) fn emit_build_object(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    pairs: &[(std::sync::Arc<str>, ValueId)],
) -> Result<Value, String> {
    let idx = shape_index(ctx, pairs)?;
    let count = pairs.len();
    let bytes = ctx.helpers.object_layout.data_off + vn_types::ObjData::bytes_for(count);
    let vals: Vec<Value> = pairs
        .iter()
        .map(|(_, v)| boxed_value(b, ctx, values, *v))
        .collect::<Result<_, _>>()?;
    let shape = ctx
        .proto
        .resolved_shape(idx)
        .ok_or("from_mir: unresolved object shape")?;
    let slots: Vec<usize> = (0..count).map(|position| shape.slot_at(position)).collect();
    new_cell::emit(
        b,
        ctx,
        bytes,
        None,
        |b, new| {
            emit_build_object_body(b, ctx, &vals, &slots, idx, new);
            Ok(())
        },
        |b| emit_build_object_slow(b, ctx, &vals, idx),
    )
}

fn emit_build_object_body(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    vals: &[Value],
    slots: &[usize],
    shape_idx: usize,
    new: &new_cell::NewCell,
) {
    let olay = &ctx.helpers.object_layout;
    let flags = cranelift_codegen::ir::MemFlagsData::trusted();
    let r = new.at;
    let count = vals.len();
    new.stamp_header(b, olay.object_tag as u8, vn_types::cell::STATE_NEEDS_DROP);
    let body = b.ins().iadd_imm_u(r, vn_types::cell::HEADER_BYTES as i64);
    let data = b.ins().iadd_imm_u(r, olay.data_off as i64);
    new_cell::zero_fill(b, r, vn_types::cell::HEADER_BYTES + 8, olay.data_off);
    let tag_v = b.ins().iconst(types::I8, olay.object_tag as i64);
    b.ins().store(flags, tag_v, body, 0);
    b.ins().store(
        flags,
        data,
        body,
        (olay.payload_off - vn_types::cell::HEADER_BYTES) as i32,
    );
    let len_meta = b.ins().iconst(types::I64, count as i64);
    b.ins()
        .store(flags, len_meta, r, olay.payload_len_off as i32);
    let shape_v = crate::clif::reloc::abs_value(b, vn_jit_image::AbsSym::Shape(shape_idx as u32));
    let rc_lay = &ctx.helpers.call_layout;
    let shape_ctl = b.ins().iadd_imm_s(shape_v, -(rc_lay.rc_value_off as i64));
    b.ins().store(flags, shape_ctl, data, olay.shape_off as i32);
    let strong = b
        .ins()
        .load(types::I64, flags, shape_ctl, rc_lay.rc_strong_off as i32);
    let strong1 = b.ins().iadd_imm_u(strong, 1);
    b.ins()
        .store(flags, strong1, shape_ctl, rc_lay.rc_strong_off as i32);
    let len_v = b.ins().iconst(types::I32, count as i64);
    b.ins().store(flags, len_v, data, olay.len_off as i32);
    let zero32 = b.ins().iconst(types::I32, 0);
    b.ins()
        .store(flags, zero32, data, (olay.len_off + 4) as i32);
    let zero64 = b.ins().iconst(types::I64, 0);
    b.ins()
        .store(flags, zero64, data, (olay.values_off - 8) as i32);
    for (v, slot) in vals.iter().zip(slots) {
        b.ins()
            .store(flags, *v, data, (olay.values_off + slot * 16) as i32);
    }
}

fn emit_build_object_slow(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    vals: &[Value],
    idx: usize,
) -> Result<Value, String> {
    let ectx = exec_ctx(ctx);
    let count = vals.len();
    let slot = b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(
        cranelift_codegen::ir::StackSlotKind::ExplicitSlot,
        (count.max(1) * 16) as u32,
        4,
    ));
    let addr = b.ins().stack_addr(types::I64, slot, 0);
    for (i, v) in vals.iter().enumerate() {
        b.ins().store(
            cranelift_codegen::ir::MemFlagsData::trusted(),
            *v,
            addr,
            (i * 16) as i32,
        );
    }
    let count_v = b.ins().iconst(types::I64, count as i64);
    let shape_v = crate::clif::reloc::abs_value(b, vn_jit_image::AbsSym::Shape(idx as u32));
    super::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.build_object_window,
        &[ectx, addr, count_v, shape_v],
    )?;
    Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx))
}
