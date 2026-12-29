use super::Ctx;
use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::cell::{
    class_for, BLOCK_BYTES, BLOCK_VISIT_OFF, CELL_CLASSES, LANE_BUMP_OFF, LANE_END_OFF,
    SIZE_CLASS_LANE_OFF, SIZE_CLASS_STRIDE,
};
use vn_types::vm_value::KIND_HEAP;

const YOUNG: i64 = 3;

pub(super) struct NewCell {
    pub(super) at: Value,
    class: usize,
}

impl NewCell {
    pub(super) fn stamp_header(&self, b: &mut FunctionBuilder, kind: u8, state_bits: u8) {
        let flags = MemFlagsData::trusted();
        let header =
            YOUNG | i64::from(state_bits) | (i64::from(kind) << 8) | ((self.class as i64) << 16);
        let header = b.ins().iconst(types::I64, header);
        b.ins().store(flags, header, self.at, 0);
        if state_bits != 0 {
            let block = b.ins().band_imm_s(self.at, -(BLOCK_BYTES as i64));
            let bits = b.ins().iconst(types::I64, i64::from(state_bits));
            b.ins().istore8(flags, bits, block, BLOCK_VISIT_OFF as i32);
        }
    }
}

pub(super) fn emit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    bytes: usize,
    refuse: Option<Value>,
    init: impl FnOnce(&mut FunctionBuilder, &NewCell) -> Result<(), String>,
    slow: impl FnOnce(&mut FunctionBuilder) -> Result<Value, String>,
) -> Result<Value, String> {
    let Some(class) = class_for(bytes).filter(|_| !vn_jit_image::config::config().alloc_slow)
    else {
        return slow(b);
    };
    let cell_bytes = CELL_CLASSES[class] as i64;
    let layout = &ctx.helpers.instance_alloc;
    let flags = MemFlagsData::trusted();
    let ectx = super::heap::exec_ctx(ctx);

    let heap = b.ins().load(
        types::I64,
        flags,
        ectx,
        ctx.helpers.heap_field_offset as i32,
    );
    let hotspot = b
        .ins()
        .load(types::I64, flags, heap, layout.hotspot_off as i32);
    let watched = b.ins().icmp_imm_u(IntCC::NotEqual, hotspot, 0);
    let native = b.ins().load(
        types::I8,
        flags,
        heap,
        (layout.cells_off + layout.native_off) as i32,
    );
    let native = b.ins().icmp_imm_u(IntCC::NotEqual, native, 0);
    let lane =
        layout.cells_off + layout.classes_off + class * SIZE_CLASS_STRIDE + SIZE_CLASS_LANE_OFF;
    let bump = b
        .ins()
        .load(types::I64, flags, heap, (lane + LANE_BUMP_OFF) as i32);
    let end = b
        .ins()
        .load(types::I64, flags, heap, (lane + LANE_END_OFF) as i32);
    let full = b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, bump, end);

    let slow_block = cold_block(b);
    let taken = b.create_block();
    let join = b.create_block();
    b.append_block_param(join, types::I128);

    let guard = b.ins().bor(watched, native);
    let guard = b.ins().bor(guard, full);
    let guard = match refuse {
        Some(refuse) => b.ins().bor(guard, refuse),
        None => guard,
    };
    b.ins().brif(guard, slow_block, &[], taken, &[]);

    b.switch_to_block(taken);
    let after = b.ins().iadd_imm_u(bump, cell_bytes);
    b.ins()
        .store(flags, after, heap, (lane + LANE_BUMP_OFF) as i32);
    init(b, &NewCell { at: bump, class })?;
    let tag = b.ins().iconst(types::I64, KIND_HEAP as i64);
    let boxed = b.ins().iconcat(tag, bump);
    b.ins().jump(join, &[boxed.into()]);

    b.switch_to_block(slow_block);
    let made = slow(b)?;
    b.ins().jump(join, &[made.into()]);

    b.switch_to_block(join);
    Ok(b.block_params(join)[0])
}

pub(super) fn zero_fill(b: &mut FunctionBuilder, at: Value, from: usize, to: usize) {
    let flags = MemFlagsData::trusted();
    let mut off = from;
    for ty in [types::I128, types::I64, types::I32, types::I16, types::I8] {
        let size = ty.bytes() as usize;
        if off + size > to {
            continue;
        }
        let zero = if ty == types::I128 {
            let half = b.ins().iconst(types::I64, 0);
            b.ins().iconcat(half, half)
        } else {
            b.ins().iconst(ty, 0)
        };
        while off + size <= to {
            b.ins().store(flags, zero, at, off as i32);
            off += size;
        }
    }
}
