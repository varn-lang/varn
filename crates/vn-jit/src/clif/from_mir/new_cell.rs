use super::Ctx;
use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::cell::{
    class_for, CELL_CLASSES, LANE_BUMP_OFF, LANE_END_OFF, LANE_FREE_OFF, SIZE_CLASS_LANE_OFF,
    SIZE_CLASS_STRIDE, VEC_CAP_OFF, VEC_LEN_OFF, VEC_PTR_OFF,
};
use vn_types::vm_value::KIND_HEAP;

const YOUNG: i64 = 3;
const NEXT_FREE_OFF: i32 = 8;

pub(super) struct NewCell {
    pub(super) at: Value,
    class: usize,
}

impl NewCell {
    pub(super) fn stamp_header(&self, b: &mut FunctionBuilder, kind: u8, state_bits: u8) {
        let header =
            YOUNG | i64::from(state_bits) | (i64::from(kind) << 8) | ((self.class as i64) << 16);
        let header = b.ins().iconst(types::I64, header);
        b.ins().store(MemFlagsData::trusted(), header, self.at, 0);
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
    let cells = b.ins().iadd_imm_u(heap, layout.cells_off as i64);
    let native = b
        .ins()
        .load(types::I8, flags, cells, layout.native_off as i32);
    let native = b.ins().icmp_imm_u(IntCC::NotEqual, native, 0);

    let born = b
        .ins()
        .iadd_imm_u(heap, (layout.young_off + layout.born_off) as i64);
    let born_ptr = b.ins().load(types::I64, flags, born, VEC_PTR_OFF as i32);
    let born_len = b.ins().load(types::I64, flags, born, VEC_LEN_OFF as i32);
    let born_cap = b.ins().load(types::I64, flags, born, VEC_CAP_OFF as i32);
    let born_full = b
        .ins()
        .icmp(IntCC::UnsignedGreaterThanOrEqual, born_len, born_cap);

    let classes = b.ins().load(
        types::I64,
        flags,
        cells,
        (layout.classes_off + VEC_PTR_OFF) as i32,
    );
    let lane = b.ins().iadd_imm_u(
        classes,
        (class * SIZE_CLASS_STRIDE + SIZE_CLASS_LANE_OFF) as i64,
    );
    let free = b.ins().load(types::I64, flags, lane, LANE_FREE_OFF as i32);

    let slow_block = cold_block(b);
    let choose = b.create_block();
    let from_free = b.create_block();
    let from_bump = b.create_block();
    let bumped = b.create_block();
    let taken = b.create_block();
    let join = b.create_block();
    b.append_block_param(taken, types::I64);
    b.append_block_param(join, types::I128);

    let guard = b.ins().bor(watched, native);
    let guard = b.ins().bor(guard, born_full);
    let guard = match refuse {
        Some(refuse) => b.ins().bor(guard, refuse),
        None => guard,
    };
    b.ins().brif(guard, slow_block, &[], choose, &[]);

    b.switch_to_block(choose);
    let has_free = b.ins().icmp_imm_u(IntCC::NotEqual, free, 0);
    b.ins().brif(has_free, from_free, &[], from_bump, &[]);

    b.switch_to_block(from_free);
    let next = b.ins().load(types::I64, flags, free, NEXT_FREE_OFF);
    b.ins().store(flags, next, lane, LANE_FREE_OFF as i32);
    b.ins().jump(taken, &[free.into()]);

    b.switch_to_block(from_bump);
    let bump = b.ins().load(types::I64, flags, lane, LANE_BUMP_OFF as i32);
    let end = b.ins().load(types::I64, flags, lane, LANE_END_OFF as i32);
    let after = b.ins().iadd_imm_u(bump, cell_bytes);
    let full = b.ins().icmp(IntCC::UnsignedGreaterThan, after, end);
    b.ins().brif(full, slow_block, &[], bumped, &[]);

    b.switch_to_block(bumped);
    b.ins().store(flags, after, lane, LANE_BUMP_OFF as i32);
    b.ins().jump(taken, &[bump.into()]);

    b.switch_to_block(taken);
    let at = b.block_params(taken)[0];
    init(b, &NewCell { at, class })?;
    let place = b.ins().ishl_imm_u(born_len, 3);
    let place = b.ins().iadd(born_ptr, place);
    b.ins().store(flags, at, place, 0);
    let births = b.ins().iadd_imm_u(born_len, 1);
    b.ins().store(flags, births, born, VEC_LEN_OFF as i32);
    let tag = b.ins().iconst(types::I64, KIND_HEAP as i64);
    let boxed = b.ins().iconcat(tag, at);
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
