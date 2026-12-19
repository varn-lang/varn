use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_core::layout::{
    ScalarRepr, COMPACT_BOOL_NULL, COMPACT_CHAR_NULL, COMPACT_F32_NULL, COMPACT_NARROW_NULL,
    COMPACT_REF_NULL, COMPACT_VARIANT_NULL,
};
use vn_types::chunk::{CacheEntry, ICKind};
use vn_types::vm_value::{KIND_HEAP, KIND_NULL};

use super::super::super::emit::{box_bool, box_f64, box_int, box_niche, unbox_niche, KIND_MASK};
use super::super::Ctx;
mod scalars;
use scalars::*;

pub(super) fn emit_instance_hit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    object_payload: Value,
    cell_kind: Value,
    closure: Value,
    cs: u16,
    merge: Block,
    slow: Block,
) {
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let is_inst = b.ins().icmp_imm_u(
        IntCC::Equal,
        cell_kind,
        vn_types::cell::CELL_KIND_INSTANCE as i64,
    );
    let inst = b.create_block();
    b.ins().brif(is_inst, inst, &[], slow, &[]);
    b.switch_to_block(inst);

    let class_id32 = b.ins().load(
        types::I32,
        m,
        object_payload,
        (vn_types::cell::INST_CELL_DATA_OFF + vn_types::INST_CLASS_ID_OFF) as i32,
    );
    let class_id = b.ins().uextend(types::I64, class_id32);
    let data_base = b.ins().iadd_imm_u(
        object_payload,
        (vn_types::cell::INST_CELL_DATA_OFF + vn_types::INST_PAYLOAD_OFF) as i64,
    );
    let ic_base = b.ins().load(
        types::I64,
        m,
        closure,
        ctx.helpers.closure_ic_entries_offset as i32,
    );
    let slot_base = b.ins().iadd_imm_u(
        ic_base,
        i64::from(cs) * (ctx.helpers.poly_ic_slot_size as i64),
    );

    let mut next = b.create_block();
    b.ins().jump(next, &[]);
    for i in 0..vn_types::chunk::IC_WAYS {
        b.switch_to_block(next);
        next = b.create_block();
        let hit = b.create_block();
        let entry = b
            .ins()
            .iadd_imm_u(slot_base, (i * std::mem::size_of::<CacheEntry>()) as i64);
        let id32 = b.ins().load(types::I32, m, entry, 0);
        let id = b.ins().uextend(types::I64, id32);
        let kind = b.ins().uload8(types::I64, m, entry, 6);
        let id_eq = b.ins().icmp(IntCC::Equal, id, class_id);
        let kind_ok = b
            .ins()
            .icmp_imm_u(IntCC::Equal, kind, ICKind::INSTANCE_FIELD as i64);
        let matched = b.ins().band(id_eq, kind_ok);
        b.ins().brif(matched, hit, &[], next, &[]);

        b.switch_to_block(hit);
        let offset32 = b.ins().load(
            types::I32,
            m,
            entry,
            std::mem::offset_of!(CacheEntry, offset) as i32,
        );
        let offset = b.ins().uextend(types::I64, offset32);
        let access = b.ins().uload8(
            types::I64,
            m,
            entry,
            std::mem::offset_of!(CacheEntry, access) as i32,
        );
        let addr = b.ins().iadd(data_base, offset);
        emit_scalar_read(b, access, addr, merge, slow);
    }
    b.switch_to_block(next);
    b.ins().jump(slow, &[]);
}

pub(super) fn emit_instance_store(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    object_payload: Value,
    cell_kind: Value,
    closure: Value,
    cs: u16,
    value: Value,
    young: Value,
    cont: Block,
    slow: Block,
) {
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let is_inst = b.ins().icmp_imm_u(
        IntCC::Equal,
        cell_kind,
        vn_types::cell::CELL_KIND_INSTANCE as i64,
    );
    let inst = b.create_block();
    b.ins().brif(is_inst, inst, &[], slow, &[]);
    b.switch_to_block(inst);

    let class_id32 = b.ins().load(
        types::I32,
        m,
        object_payload,
        (vn_types::cell::INST_CELL_DATA_OFF + vn_types::INST_CLASS_ID_OFF) as i32,
    );
    let class_id = b.ins().uextend(types::I64, class_id32);
    let data_base = b.ins().iadd_imm_u(
        object_payload,
        (vn_types::cell::INST_CELL_DATA_OFF + vn_types::INST_PAYLOAD_OFF) as i64,
    );
    let ic_base = b.ins().load(
        types::I64,
        m,
        closure,
        ctx.helpers.closure_ic_entries_offset as i32,
    );
    let slot_base = b.ins().iadd_imm_u(
        ic_base,
        i64::from(cs) * (ctx.helpers.poly_ic_slot_size as i64),
    );
    let (value_tag, value_payload) = b.ins().isplit(value);
    let value_kind = b.ins().band_imm_u(value_tag, KIND_MASK);

    let mut next = b.create_block();
    b.ins().jump(next, &[]);
    for i in 0..vn_types::chunk::IC_WAYS {
        b.switch_to_block(next);
        next = b.create_block();
        let hit = b.create_block();
        let entry = b
            .ins()
            .iadd_imm_u(slot_base, (i * std::mem::size_of::<CacheEntry>()) as i64);
        let id32 = b.ins().load(types::I32, m, entry, 0);
        let id = b.ins().uextend(types::I64, id32);
        let kind = b.ins().uload8(types::I64, m, entry, 6);
        let id_eq = b.ins().icmp(IntCC::Equal, id, class_id);
        let kind_ok = b
            .ins()
            .icmp_imm_u(IntCC::Equal, kind, ICKind::INSTANCE_FIELD as i64);
        let matched = b.ins().band(id_eq, kind_ok);
        b.ins().brif(matched, hit, &[], next, &[]);

        b.switch_to_block(hit);
        let offset32 = b.ins().load(
            types::I32,
            m,
            entry,
            std::mem::offset_of!(CacheEntry, offset) as i32,
        );
        let offset = b.ins().uextend(types::I64, offset32);
        let access = b.ins().uload8(
            types::I64,
            m,
            entry,
            std::mem::offset_of!(CacheEntry, access) as i32,
        );
        let addr = b.ins().iadd(data_base, offset);
        emit_scalar_write(
            b,
            access,
            addr,
            value,
            value_kind,
            value_payload,
            young,
            cont,
            slow,
        );
    }
    b.switch_to_block(next);
    b.ins().jump(slow, &[]);
}
