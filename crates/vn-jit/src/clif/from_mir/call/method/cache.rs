use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{types, Block, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::super::emit;
use super::super::super::{heap, props, Ctx, Out};
use super::super::slow_note::because;
use vn_jit_image::SlowCall;
use vn_types::ssa::ValueId;

pub(super) fn instance_class(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    receiver: (Value, Value),
    cs: u16,
    slow: Block,
) -> Value {
    let (rt, rp) = receiver;
    let m = MemFlagsData::trusted();
    let kind = b.ins().band_imm_u(rt, emit::KIND_MASK);
    let is_heap = b.ins().icmp_imm_u(IntCC::Equal, kind, emit::HEAP_KIND);
    let is_heap = props::only_when_cached(b, cs, is_heap);
    let chk = b.create_block();
    let uncached = because(b, SlowCall::NoCachedClass);
    b.ins().brif(is_heap, chk, &[], slow, &[uncached]);
    b.switch_to_block(chk);
    let tag = b
        .ins()
        .uload8(types::I64, m, rp, ctx.helpers.array_layout.kind_off as i32);
    let is_instance =
        b.ins()
            .icmp_imm_u(IntCC::Equal, tag, vn_types::cell::CELL_KIND_INSTANCE as i64);
    let ok = b.create_block();
    let uncached = because(b, SlowCall::NoCachedClass);
    b.ins().brif(is_instance, ok, &[], slow, &[uncached]);
    b.switch_to_block(ok);
    let class_id = b.ins().load(
        types::I32,
        m,
        rp,
        (vn_types::cell::INST_CELL_DATA_OFF + vn_types::INST_CLASS_ID_OFF) as i32,
    );
    b.ins().uextend(types::I64, class_id)
}

pub(super) struct Way {
    pub entry: Value,
    pub class: Value,
    pub id: Value,
    pub kind: Value,
}

pub(super) struct Site<'a> {
    pub closure: Value,
    pub cs: u16,
    pub class_id: Value,
    pub arity: usize,
    pub slow: Block,
    pub ctx: &'a Ctx<'a>,
}

pub(super) fn probe_ways(
    b: &mut FunctionBuilder,
    site: &Site<'_>,
    accepts: impl Fn(&mut FunctionBuilder, Value) -> Value,
    carried: impl Fn(&mut FunctionBuilder, &Way) -> Vec<Value>,
) -> Vec<Value> {
    let helpers = site.ctx.helpers;
    let m = MemFlagsData::trusted();
    let ic_base = b.ins().load(
        types::I64,
        m,
        site.closure,
        helpers.closure_ic_entries_offset as i32,
    );
    let slot_base = b.ins().iadd_imm_u(
        ic_base,
        i64::from(site.cs) * (helpers.poly_ic_slot_size as i64),
    );
    let resolved = b.create_block();
    for _ in 0..site.arity {
        b.append_block_param(resolved, types::I64);
    }
    let entry_size = std::mem::size_of::<vn_types::chunk::CacheEntry>() as i64;
    let mut next = b.create_block();
    b.ins().jump(next, &[]);
    for way in 0..vn_types::chunk::IC_WAYS {
        b.switch_to_block(next);
        next = b.create_block();
        let hit = b.create_block();
        let entry = b.ins().iadd_imm_u(slot_base, way as i64 * entry_size);
        let id = b.ins().load(types::I32, m, entry, 0);
        let id = b.ins().uextend(types::I64, id);
        let kind = b.ins().uload8(types::I64, m, entry, 6);
        let id_eq = b.ins().icmp(IntCC::Equal, id, site.class_id);
        let accepted = accepts(b, kind);
        let matched = b.ins().band(id_eq, accepted);
        b.ins().brif(matched, hit, &[], next, &[]);

        b.switch_to_block(hit);
        let control = b.ins().load(types::I64, m, entry, 8);
        let has_class = b.ins().icmp_imm_u(IntCC::NotEqual, control, 0);
        let go = b.create_block();
        b.ins().brif(has_class, go, &[], next, &[]);
        b.switch_to_block(go);
        let class = b
            .ins()
            .iadd_imm_u(control, helpers.call_layout.rc_value_off as i64);
        let found = Way {
            entry,
            class,
            id,
            kind,
        };
        let args: Vec<cranelift_codegen::ir::BlockArg> =
            carried(b, &found).into_iter().map(Into::into).collect();
        b.ins().jump(resolved, &args);
    }
    b.switch_to_block(next);
    let uncached = because(b, SlowCall::NoCachedClass);
    b.ins().jump(site.slow, &[uncached]);

    b.switch_to_block(resolved);
    b.block_params(resolved).to_vec()
}

pub(super) fn vtable_method(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    class: Value,
    slot: Value,
) -> Value {
    let m = MemFlagsData::trusted();
    let table = b.ins().load(
        types::I64,
        m,
        class,
        ctx.helpers.call_layout.class_vtable_ptr_off as i32,
    );
    let offset = b.ins().ishl_imm_u(slot, 4);
    let at = b.ins().iadd(table, offset);
    b.ins().load(types::I128, m, at, 0)
}

pub(super) fn boxed_landing(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    dest: Option<ValueId>,
    landed: Out,
) -> Value {
    let kind = dest
        .map(|d| ctx.mir.value_ty(d))
        .unwrap_or(vn_types::register_meta::SlotKind::Dynamic);
    match landed {
        Out::Native(v) => heap::box_native(b, kind, v),
        Out::Boxed(v) | Out::Trusted(v) => v,
    }
}
