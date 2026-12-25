use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::Ctx;
use crate::clif::emit::cold_block;
use vn_types::register_meta::SlotKind;
use vn_types::value::{SlotIndex, TableLayout};
use vn_types::vm_value::{KIND_HEAP, KIND_INT, KIND_MASK, KIND_SSO};
use vn_types::VmValue;

pub(super) struct Outcomes {
    pub found: Block,
    pub absent: Block,
    pub undecided: Block,
}

impl Outcomes {
    pub(super) fn new(b: &mut FunctionBuilder) -> Self {
        let found = b.create_block();
        b.append_block_param(found, types::I64);
        Self {
            found,
            absent: b.create_block(),
            undecided: cold_block(b),
        }
    }
}

#[derive(Clone, Copy)]
enum Key {
    Int { payload: Value },
    Text { tag: Value, payload: Value },
}

impl Key {
    fn hash_word(self, b: &mut FunctionBuilder) -> Value {
        match self {
            Key::Int { payload } => payload,
            Key::Text { tag, payload } => {
                let identity = b.ins().imul_imm_s(tag, VmValue::IDENTITY_MULTIPLIER as i64);
                b.ins().bxor(payload, identity)
            }
        }
    }
}

pub(super) fn emit_probe(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    cell: Value,
    kind: SlotKind,
    (tag, payload): (Value, Value),
    layout: TableLayout,
    to: &Outcomes,
) {
    let key = match kind {
        SlotKind::Int => Key::Int { payload },
        SlotKind::Str => {
            let (tag, payload) = emit_text_key(b, ctx, (tag, payload), to.undecided);
            Key::Text { tag, payload }
        }
        SlotKind::U64
        | SlotKind::Float
        | SlotKind::F32
        | SlotKind::Bool
        | SlotKind::Char
        | SlotKind::Variant
        | SlotKind::Ref
        | SlotKind::Dynamic => {
            b.ins().jump(to.undecided, &[]);
            return;
        }
    };
    let flags = MemFlagsData::trusted();
    let payload_off = ctx.helpers.array_layout.payload_off as i32;
    let table = b.ins().load(types::I64, flags, cell, payload_off);
    let entries = b
        .ins()
        .load(types::I64, flags, table, layout.entries_ptr as i32);
    let slot_count = b
        .ins()
        .load(types::I64, flags, table, layout.slots_len as i32);
    let scan = b.create_block();
    let hashed = b.create_block();
    b.ins().brif(slot_count, hashed, &[], scan, &[]);

    b.switch_to_block(scan);
    emit_scan(b, table, entries, key, layout, to);

    b.switch_to_block(hashed);
    emit_hashed(b, table, entries, slot_count, key, layout, to);
}

fn has_kind(b: &mut FunctionBuilder, tag: Value, kind: u64) -> Value {
    let held = b.ins().band_imm_u(tag, KIND_MASK as i64);
    b.ins().icmp_imm_u(IntCC::Equal, held, kind as i64)
}

fn emit_text_key(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    (tag, payload): (Value, Value),
    undecided: Block,
) -> (Value, Value) {
    let flags = MemFlagsData::trusted();
    let layout = &ctx.helpers.str_layout;
    let long = b.create_block();
    let numbered = b.create_block();
    let ready = b.create_block();
    let key_tag = b.append_block_param(ready, types::I64);
    let key = b.append_block_param(ready, types::I64);
    let is_short = has_kind(b, tag, KIND_SSO);
    b.ins()
        .brif(is_short, ready, &[tag.into(), payload.into()], long, &[]);

    b.switch_to_block(long);
    let is_cell = has_kind(b, tag, KIND_HEAP);
    b.ins().brif(is_cell, numbered, &[], undecided, &[]);

    b.switch_to_block(numbered);
    let slot = b.ins().uload32(flags, payload, layout.key_off as i32);
    let exec_ctx = super::super::super::heap::exec_ctx(ctx);
    let heap = b.ins().load(
        types::I64,
        flags,
        exec_ctx,
        ctx.helpers.heap_field_offset as i32,
    );
    let cells = b
        .ins()
        .load(types::I64, flags, heap, layout.key_cells_off as i32);
    let offset = b.ins().ishl_imm_u(slot, 3);
    let at = b.ins().iadd(cells, offset);
    let cell = b.ins().load(types::I64, flags, at, 0);
    let cell_tag = b.ins().iconst(types::I64, KIND_HEAP as i64);
    b.ins()
        .brif(cell, ready, &[cell_tag.into(), cell.into()], undecided, &[]);

    b.switch_to_block(ready);
    (key_tag, key)
}

fn emit_scan(
    b: &mut FunctionBuilder,
    table: Value,
    entries: Value,
    key: Key,
    layout: TableLayout,
    to: &Outcomes,
) {
    let flags = MemFlagsData::trusted();
    let count = b
        .ins()
        .load(types::I64, flags, table, layout.entries_len as i32);
    let bytes = b.ins().imul_imm_s(count, layout.entry_bytes as i64);
    let end = b.ins().iadd(entries, bytes);
    let head = b.create_block();
    let entry = b.append_block_param(head, types::I64);
    let check = b.create_block();
    let next = b.create_block();
    b.ins().jump(head, &[entries.into()]);

    b.switch_to_block(head);
    let done = b.ins().icmp(IntCC::Equal, entry, end);
    b.ins().brif(done, to.absent, &[], check, &[]);

    b.switch_to_block(check);
    emit_compare(b, entry, key, layout, next, to);

    b.switch_to_block(next);
    let following = b.ins().iadd_imm_s(entry, layout.entry_bytes as i64);
    b.ins().jump(head, &[following.into()]);
}

fn emit_hashed(
    b: &mut FunctionBuilder,
    table: Value,
    entries: Value,
    slot_count: Value,
    key: Key,
    layout: TableLayout,
    to: &Outcomes,
) {
    let flags = MemFlagsData::trusted();
    let slots = b
        .ins()
        .load(types::I64, flags, table, layout.slots_ptr as i32);
    let mask = b.ins().iadd_imm_s(slot_count, -1);
    let word = key.hash_word(b);
    let spread = b.ins().imul_imm_s(word, SlotIndex::MULTIPLIER as i64);
    let mark = b.ins().ushr_imm_u(spread, i64::from(SlotIndex::MARK_SHIFT));
    let mixed = b.ins().bxor(spread, mark);

    let head = b.create_block();
    let at = b.append_block_param(head, types::I64);
    let occupied = b.create_block();
    let marked = b.create_block();
    let next = b.create_block();
    b.ins().jump(head, &[mixed.into()]);

    b.switch_to_block(head);
    let at = b.ins().band(at, mask);
    let offset = b.ins().ishl_imm_u(at, 3);
    let slot_at = b.ins().iadd(slots, offset);
    let slot = b.ins().load(types::I64, flags, slot_at, 0);
    b.ins().brif(slot, occupied, &[], to.absent, &[]);

    b.switch_to_block(occupied);
    let slot_mark = b.ins().ushr_imm_u(slot, i64::from(SlotIndex::MARK_SHIFT));
    let same_mark = b.ins().icmp(IntCC::Equal, slot_mark, mark);
    b.ins().brif(same_mark, marked, &[], next, &[]);

    b.switch_to_block(marked);
    let position = b.ins().band_imm_u(slot, SlotIndex::POSITION_MASK as i64);
    let past = b.ins().imul_imm_s(position, layout.entry_bytes as i64);
    let after = b.ins().iadd(entries, past);
    let entry = b.ins().iadd_imm_s(after, -(layout.entry_bytes as i64));
    emit_compare(b, entry, key, layout, next, to);

    b.switch_to_block(next);
    let following = b.ins().iadd_imm_s(at, 1);
    b.ins().jump(head, &[following.into()]);
}

fn emit_compare(
    b: &mut FunctionBuilder,
    entry: Value,
    key: Key,
    layout: TableLayout,
    next: Block,
    to: &Outcomes,
) {
    let flags = MemFlagsData::trusted();
    let tag_off = (layout.key + VmValue::TAG_OFF) as i32;
    let payload_off = (layout.key + VmValue::PAYLOAD_OFF) as i32;
    let held_tag = b.ins().load(types::I64, flags, entry, tag_off);
    let held = b.ins().load(types::I64, flags, entry, payload_off);
    match key {
        Key::Int { payload } => {
            let comparable = b.create_block();
            let is_int = has_kind(b, held_tag, KIND_INT);
            b.ins().brif(is_int, comparable, &[], to.undecided, &[]);
            b.switch_to_block(comparable);
            let same = b.ins().icmp(IntCC::Equal, held, payload);
            b.ins().brif(same, to.found, &[entry.into()], next, &[]);
        }
        Key::Text { tag, payload } => {
            let tags = b.ins().bxor(held_tag, tag);
            let payloads = b.ins().bxor(held, payload);
            let differ = b.ins().bor(tags, payloads);
            b.ins().brif(differ, next, &[], to.found, &[entry.into()]);
        }
    }
}
