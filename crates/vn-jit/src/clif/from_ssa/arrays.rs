use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_core::ArrayStorage;

use super::super::emit::{
    array_disc, box_bool, box_char, box_f64, box_int, box_u64, emit_array_payload, unbox_bool,
    unbox_char, unbox_f64_coerce, unbox_int,
};
use super::{heap, load_value, Ctx, Out};
use vn_types::ssa::ValueId;
use vn_types::vm_value::KIND_HEAP;
mod elements;
use elements::*;
mod access;
pub(super) use access::*;

pub(super) fn view(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    slow: Block,
) -> Result<(Value, Value, Value), String> {
    let Some(v) = ctx.views.of(object) else {
        let obj = heap::boxed_value(b, ctx, values, object)?;
        return Ok(resolve(b, ctx, obj, slow));
    };
    let data = b.use_var(v.data);
    let len = b.use_var(v.len);
    let disc = b.use_var(v.disc);
    let pinned_here = ctx
        .pinned_bodies
        .borrow()
        .get(&object)
        .is_some_and(|body| body.contains(&ctx.emitting_block.get()));
    if pinned_here {
        let valid = b.create_block();
        b.ins().brif(data, valid, &[], slow, &[]);
        b.switch_to_block(valid);
        return Ok((data, len, disc));
    }
    let ready = b.create_block();
    for _ in 0..3 {
        b.append_block_param(ready, types::I64);
    }
    let miss = b.create_block();
    b.ins().brif(
        data,
        ready,
        &[data.into(), len.into(), disc.into()],
        miss,
        &[],
    );

    b.switch_to_block(miss);
    let obj = heap::boxed_value(b, ctx, values, object)?;
    let (d, l, di) = resolve(b, ctx, obj, slow);
    b.def_var(v.data, d);
    b.def_var(v.len, l);
    b.def_var(v.disc, di);

    super::store::drop_home_addrs(ctx);
    b.ins().jump(ready, &[d.into(), l.into(), di.into()]);

    b.switch_to_block(ready);
    let p = b.block_params(ready);
    Ok((p[0], p[1], p[2]))
}

pub(super) fn resolve(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    obj: Value,
    slow: Block,
) -> (Value, Value, Value) {
    let lay = &ctx.helpers.array_layout;
    let payload = emit_array_payload(b, obj, lay, slow);
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let data = b
        .ins()
        .load(types::I64, m, payload, lay.elems_ptr_off as i32);
    let len = b
        .ins()
        .load(types::I64, m, payload, lay.elems_len_off as i32);
    let disc = array_disc(b, payload, lay);
    (data, len, disc)
}

fn bounds(b: &mut FunctionBuilder, key: Value, len: Value, slow: Block) {
    let in_bounds = b.ins().icmp(IntCC::UnsignedLessThan, key, len);
    let hit = b.create_block();
    b.ins().brif(in_bounds, hit, &[], slow, &[]);
    b.switch_to_block(hit);
}
