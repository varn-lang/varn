use std::collections::{BTreeMap, BTreeSet};

use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::{FunctionBuilder, Variable};
use vn_core::ArrayStorage;
use vn_types::mir::{MirTy, RefShape, ViewKind};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;

use super::super::emit::{
    array_disc, box_int, emit_array_payload, is_past_the_barrier, trusted_array_payload, HEAP_KIND,
    KIND_MASK,
};
use super::arrays::ElemCodegen;
use super::{exceptions, heap, load_value, Ctx, Out};
use crate::clif::emit::cold_block;

use vn_types::mir::{MirOp, MirProto};

#[derive(Clone, Copy)]
pub(crate) struct ElementView {
    pub data: Variable,
    pub len: Variable,
    pub disc: Variable,
}

pub(crate) struct Views {
    elements: BTreeMap<ValueId, ElementView>,
    settled: BTreeSet<ValueId>,
}

impl Views {
    pub(super) fn declare(b: &mut FunctionBuilder, mir: &MirProto) -> Self {
        let mut elements = BTreeMap::new();
        for inst in mir.blocks.iter().flat_map(|blk| &blk.insts) {
            if let (Some(d), MirOp::ArrayView { .. }) = (inst.def(), &inst.op) {
                elements.insert(
                    d,
                    ElementView {
                        data: b.declare_var(types::I64),
                        len: b.declare_var(types::I64),
                        disc: b.declare_var(types::I64),
                    },
                );
            }
        }
        Views {
            elements,
            settled: views_of_settled_storage(mir),
        }
    }

    pub(super) fn element(&self, view: ValueId) -> Option<ElementView> {
        self.elements.get(&view).copied()
    }

    fn is_settled(&self, view: ValueId) -> bool {
        self.settled.contains(&view)
    }
}

fn views_of_settled_storage(mir: &MirProto) -> BTreeSet<ValueId> {
    let mut settled = BTreeSet::new();
    for inst in mir.blocks.iter().flat_map(|blk| &blk.insts) {
        if let (Some(view), MirOp::ArrayView { array, .. }) = (inst.def(), &inst.op)
            && let Some(storage) = settled_storage(mir, *array)
            && mir.values[view.0 as usize].ty == MirTy::View(ViewKind::Array(storage))
        {
            settled.insert(view);
        }
    }
    settled
}

fn settled_storage(mir: &MirProto, array: ValueId) -> Option<ArrayStorage> {
    let MirTy::Ref {
        shape: RefShape::Array(held),
        nullable: false,
    } = mir.values[array.0 as usize].ty
    else {
        return None;
    };
    held.settled.then_some(held.storage)
}

struct Target {
    data: Value,
    len: Value,
    disc: Value,
}

#[derive(Clone, Copy)]
pub(super) struct Access {
    pub view: ValueId,
    pub array: ValueId,
    pub index: ValueId,
    pub checked: bool,
}

fn kind_of(ctx: &Ctx<'_>, view: ValueId) -> Result<ViewKind, String> {
    if let MirTy::View(kind) = ctx.mir.values[view.0 as usize].ty {
        Ok(kind)
    } else {
        Err(format!("from_mir: v{} is not a view", view.0))
    }
}

pub(super) fn emit_view(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    view: ValueId,
    array: ValueId,
) -> Result<(), String> {
    let kind = kind_of(ctx, view)?;
    let vars = ctx
        .views
        .element(view)
        .ok_or("from_mir: view without variables")?;
    let obj = heap::boxed_value(b, ctx, values, array)?;
    if kind == ViewKind::Text {
        let bytes = super::text::open(b, ctx, obj);
        b.def_var(vars.data, bytes.data);
        b.def_var(vars.len, bytes.len);
        b.def_var(vars.disc, bytes.known);
        return Ok(());
    }
    if let (true, ViewKind::Array(storage)) = (ctx.views.is_settled(view), kind) {
        let payload = trusted_array_payload(b, obj, &ctx.helpers.array_layout);
        let (data, len) = extent(b, ctx, payload);
        let disc = b.ins().iconst(types::I64, i64::from(storage.bits()));
        b.def_var(vars.data, data);
        b.def_var(vars.len, len);
        b.def_var(vars.disc, disc);
        return Ok(());
    }
    let absent = cold_block(b);
    let done = b.create_block();
    for _ in 0..3 {
        b.append_block_param(done, types::I64);
    }
    let target = match kind {
        ViewKind::Array(storage) => {
            let lay = &ctx.helpers.array_layout;
            let payload = if is_surely_indexable(ctx.mir, array) {
                trusted_array_payload(b, obj, lay)
            } else {
                emit_array_payload(b, obj, lay, absent)
            };
            array_target(b, ctx, payload, storage, absent)
        }
        ViewKind::Bytes => bytes_target(b, ctx, obj, absent),
        ViewKind::Text => return Err("from_mir: a text opens through its own view".into()),
    };
    b.ins().jump(
        done,
        &[target.data.into(), target.len.into(), target.disc.into()],
    );
    b.switch_to_block(absent);
    let zero = b.ins().iconst(types::I64, 0);
    b.ins().jump(done, &[zero.into(), zero.into(), zero.into()]);
    b.switch_to_block(done);
    let params = b.block_params(done).to_vec();
    b.def_var(vars.data, params[0]);
    b.def_var(vars.len, params[1]);
    b.def_var(vars.disc, params[2]);
    Ok(())
}

pub(super) fn is_surely_indexable(mir: &MirProto, array: ValueId) -> bool {
    matches!(
        mir.values[array.0 as usize].ty,
        MirTy::Ref {
            shape: RefShape::Array(_) | RefShape::Tuple,
            nullable: false,
        }
    )
}

fn extent(b: &mut FunctionBuilder, ctx: &Ctx<'_>, payload: Value) -> (Value, Value) {
    let lay = &ctx.helpers.array_layout;
    let m = MemFlagsData::trusted();
    let data = b
        .ins()
        .load(types::I64, m, payload, lay.elems_ptr_off as i32);
    let len = b
        .ins()
        .load(types::I64, m, payload, lay.elems_len_off as i32);
    (data, len)
}

fn array_target(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    payload: Value,
    want: ArrayStorage,
    absent: Block,
) -> Target {
    let lay = &ctx.helpers.array_layout;
    let (data, len) = extent(b, ctx, payload);
    let disc = array_disc(b, payload, lay);
    let mut fits = b
        .ins()
        .icmp_imm_u(IntCC::Equal, disc, i64::from(want.bits()));
    if want == ArrayStorage::Boxed {
        let is_ref = b
            .ins()
            .icmp_imm_u(IntCC::Equal, disc, i64::from(ArrayStorage::Ref.bits()));
        fits = b.ins().bor(fits, is_ref);
    }
    let usable = b.create_block();
    b.ins().brif(fits, usable, &[], absent, &[]);
    b.switch_to_block(usable);
    Target { data, len, disc }
}

fn bytes_target(b: &mut FunctionBuilder, ctx: &Ctx<'_>, obj: Value, absent: Block) -> Target {
    let lay = ctx.helpers.buffer_layout;
    let kind_off = ctx.helpers.array_layout.kind_off as i32;
    let m = MemFlagsData::trusted();
    let (tag, slot) = b.ins().isplit(obj);
    let kind = b.ins().band_imm_u(tag, KIND_MASK);
    let is_heap = b.ins().icmp_imm_u(IntCC::Equal, kind, HEAP_KIND);
    let check = b.create_block();
    b.ins().brif(is_heap, check, &[], absent, &[]);
    b.switch_to_block(check);
    let cell = b.ins().uload8(types::I64, m, slot, kind_off);
    let is_buffer = b
        .ins()
        .icmp_imm_u(IntCC::Equal, cell, lay.buffer_tag as i64);
    let buffer = b.create_block();
    b.ins().brif(is_buffer, buffer, &[], absent, &[]);
    b.switch_to_block(buffer);
    let base = lay.payload_off as i32;
    let rc = b
        .ins()
        .load(types::I64, m, slot, base + lay.buf_rc_off as i32);
    let rc_off = b.ins().iconst(types::I64, lay.rc_value_off as i64);
    let vec = b.ins().iadd(rc, rc_off);
    let start = b.ins().load(types::I64, m, vec, lay.vec_ptr_off as i32);
    let offset = b.ins().uload32(m, slot, base + lay.buf_offset_off as i32);
    let len = b.ins().uload32(m, slot, base + lay.buf_len_off as i32);
    Target {
        data: b.ins().iadd(start, offset),
        len,
        disc: b.ins().iconst(types::I64, 0),
    }
}

fn address(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    access: Access,
    key: Value,
    miss: Block,
) -> Result<(Value, Value), String> {
    let vars = ctx
        .views
        .element(access.view)
        .ok_or("from_mir: access without view")?;
    let data = b.use_var(vars.data);
    let disc = b.use_var(vars.disc);
    if access.checked {
        let len = b.use_var(vars.len);
        let inside = b.ins().icmp(IntCC::UnsignedLessThan, key, len);
        let hit = b.create_block();
        b.ins().brif(inside, hit, &[], miss, &[]);
        b.switch_to_block(hit);
    }
    Ok((data, disc))
}

fn yields_its_declared_type(ctx: &Ctx<'_>, array: ValueId, dest: Option<ValueId>) -> bool {
    is_surely_indexable(ctx.mir, array)
        && dest.is_some_and(|dest| ctx.mir.value_ty(dest) != SlotKind::Dynamic)
}

pub(super) fn emit_load(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    access: Access,
    dest: Option<ValueId>,
) -> Result<Out, String> {
    let kind = kind_of(ctx, access.view)?;
    let want = kind.element();
    let exec_ctx = heap::exec_ctx(ctx);
    let key = load_value(b, ctx, values, access.index)?;
    let slow = cold_block(b);
    let merge = b.create_block();
    b.append_block_param(merge, want.widened_ty());

    let (data, disc) = address(b, ctx, access, key, slow)?;
    if want == ArrayStorage::Boxed && !ctx.views.is_settled(access.view) {
        let wide = b.create_block();
        let by_ref = b.create_block();
        let is_boxed = b
            .ins()
            .icmp_imm_u(IntCC::Equal, disc, i64::from(want.bits()));
        b.ins().brif(is_boxed, wide, &[], by_ref, &[]);
        for (block, storage) in [(wide, want), (by_ref, ArrayStorage::Ref)] {
            b.switch_to_block(block);
            let offset = b.ins().ishl_imm_u(key, storage.scale());
            let at = b.ins().iadd(data, offset);
            let value = storage.load(b, at);
            b.ins().jump(merge, &[value.into()]);
        }
    } else {
        let offset = b.ins().ishl_imm_u(key, want.scale());
        let at = b.ins().iadd(data, offset);
        let value = want.load(b, at);
        b.ins().jump(merge, &[value.into()]);
    }

    b.switch_to_block(slow);
    let obj = heap::boxed_value(b, ctx, values, access.array)?;
    let (ot, op) = b.ins().isplit(obj);
    let boxed_key = box_int(b, key);
    let (kt, kp) = b.ins().isplit(boxed_key);
    exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.jit_array_get_fast,
        &[exec_ctx, ot, op, kt, kp],
    )?;
    let result = crate::clif::emit::load_native_result(b, ctx.helpers, exec_ctx);
    let result = match dest {
        Some(dest) if want == ArrayStorage::Ref => {
            let kind = ctx.mir.value_ty(dest);
            if is_surely_indexable(ctx.mir, access.array) {
                heap::unbox_dest(b, kind, result)?
            } else {
                heap::unbox_checked(b, ctx, kind, result)?
            }
        }
        Some(_) | None => want.unbox_elem(b, result),
    };
    super::store::drop_home_addrs(ctx);
    b.ins().jump(merge, &[result.into()]);

    b.switch_to_block(merge);
    let loaded = b.block_params(merge)[0];
    Ok(match kind {
        ViewKind::Array(ArrayStorage::Ref) => Out::Trusted(loaded),
        ViewKind::Array(ArrayStorage::Boxed)
            if yields_its_declared_type(ctx, access.array, dest) =>
        {
            Out::Trusted(loaded)
        }
        ViewKind::Array(ArrayStorage::Boxed) => Out::Boxed(loaded),
        ViewKind::Array(
            ArrayStorage::Int
            | ArrayStorage::Float
            | ArrayStorage::Char
            | ArrayStorage::Bool
            | ArrayStorage::I8
            | ArrayStorage::U8
            | ArrayStorage::I16
            | ArrayStorage::U16
            | ArrayStorage::I32
            | ArrayStorage::U32
            | ArrayStorage::F32
            | ArrayStorage::U64,
        ) => Out::Native(loaded),
        ViewKind::Bytes | ViewKind::Text => {
            if dest.is_some_and(|d| ctx.mir.value_ty(d) == SlotKind::Int) {
                Out::Native(loaded)
            } else {
                Out::Boxed(box_int(b, loaded))
            }
        }
    })
}

pub(super) fn emit_store(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    access: Access,
    value: ValueId,
) -> Result<(), String> {
    let want = kind_of(ctx, access.view)?.element();
    let key = load_value(b, ctx, values, access.index)?;
    let raw = load_value(b, ctx, values, value)?;
    let slow = cold_block(b);
    let merge = b.create_block();
    let (data, _) = address(b, ctx, access, key, slow)?;
    let offset = b.ins().ishl_imm_u(key, want.scale());
    let at = b.ins().iadd(data, offset);
    want.store(b, raw, at);
    b.ins().jump(merge, &[]);

    b.switch_to_block(slow);
    store_through_helper(b, ctx, values, access.array, key, value)?;
    super::store::drop_home_addrs(ctx);
    b.ins().jump(merge, &[]);

    b.switch_to_block(merge);
    Ok(())
}

fn settled_for(mir: &MirProto, array: ValueId, value: ValueId) -> Option<ArrayStorage> {
    settled_storage(mir, array).filter(|storage| match storage {
        ArrayStorage::Ref => mir.value_ty(value) == SlotKind::Ref,
        ArrayStorage::Boxed => true,
        ArrayStorage::Int
        | ArrayStorage::Float
        | ArrayStorage::Char
        | ArrayStorage::Bool
        | ArrayStorage::I8
        | ArrayStorage::U8
        | ArrayStorage::I16
        | ArrayStorage::U16
        | ArrayStorage::I32
        | ArrayStorage::U32
        | ArrayStorage::F32
        | ArrayStorage::U64 => false,
    })
}

pub(super) fn emit_tagged_store(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    array: ValueId,
    key: Value,
    value: ValueId,
) -> Result<(), String> {
    let lay = &ctx.helpers.array_layout;
    let flags = MemFlagsData::trusted();
    let slow = cold_block(b);
    let merge = b.create_block();
    let obj = heap::boxed_value(b, ctx, values, array)?;
    let raw = heap::boxed_value(b, ctx, values, value)?;
    let payload = if is_surely_indexable(ctx.mir, array) {
        trusted_array_payload(b, obj, lay)
    } else {
        emit_array_payload(b, obj, lay, slow)
    };
    let len = b
        .ins()
        .load(types::I64, flags, payload, lay.elems_len_off as i32);
    let inside = b.ins().icmp(IntCC::UnsignedLessThan, key, len);
    let (_, cell) = b.ins().isplit(obj);
    let free = is_past_the_barrier(b, cell, lay);
    let direct = b.ins().band(inside, free);
    let chosen = b.create_block();
    b.ins().brif(direct, chosen, &[], slow, &[]);

    b.switch_to_block(chosen);
    let data = b
        .ins()
        .load(types::I64, flags, payload, lay.elems_ptr_off as i32);
    let put = |b: &mut FunctionBuilder, storage: ArrayStorage| {
        let offset = b.ins().ishl_imm_u(key, storage.scale());
        let at = b.ins().iadd(data, offset);
        storage.store(b, raw, at);
        b.ins().jump(merge, &[]);
    };
    if let Some(storage) = settled_for(ctx.mir, array, value) {
        put(b, storage);
    } else {
        let disc = array_disc(b, payload, lay);
        let wide = b.create_block();
        let narrow = b.create_block();
        let is_boxed =
            b.ins()
                .icmp_imm_u(IntCC::Equal, disc, i64::from(ArrayStorage::Boxed.bits()));
        b.ins().brif(is_boxed, wide, &[], narrow, &[]);

        b.switch_to_block(narrow);
        let holds_refs =
            b.ins()
                .icmp_imm_u(IntCC::Equal, disc, i64::from(ArrayStorage::Ref.bits()));
        let (tag, _) = b.ins().isplit(raw);
        let kind = b.ins().band_imm_u(tag, KIND_MASK);
        let is_ref = b.ins().icmp_imm_u(IntCC::Equal, kind, HEAP_KIND);
        let fits = b.ins().band(holds_refs, is_ref);
        let by_ref = b.create_block();
        b.ins().brif(fits, by_ref, &[], slow, &[]);

        b.switch_to_block(wide);
        put(b, ArrayStorage::Boxed);
        b.switch_to_block(by_ref);
        put(b, ArrayStorage::Ref);
    }

    b.switch_to_block(slow);
    store_through_helper(b, ctx, values, array, key, value)?;
    super::store::drop_home_addrs(ctx);
    b.ins().jump(merge, &[]);

    b.switch_to_block(merge);
    Ok(())
}

pub(super) fn store_through_helper(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    array: ValueId,
    key: Value,
    value: ValueId,
) -> Result<(), String> {
    let exec_ctx = heap::exec_ctx(ctx);
    let obj = heap::boxed_value(b, ctx, values, array)?;
    let (ot, op) = b.ins().isplit(obj);
    let boxed_key = box_int(b, key);
    let (kt, kp) = b.ins().isplit(boxed_key);
    let (vt, vp) = heap::boxed_parts(b, ctx, values, value)?;
    exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.jit_array_set_fast,
        &[exec_ctx, ot, op, kt, kp, vt, vp],
    )?;
    Ok(())
}

pub(super) fn emit_length(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    array: ValueId,
    slow: Block,
) -> Result<Value, String> {
    let lay = &ctx.helpers.array_layout;
    let obj = heap::boxed_value(b, ctx, values, array)?;
    let payload = emit_array_payload(b, obj, lay, slow);
    Ok(b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        payload,
        lay.elems_len_off as i32,
    ))
}

pub(super) fn emit_covers(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    guards: &[(ValueId, i64)],
) -> Result<Value, String> {
    let mut covered = b.ins().iconst(types::I64, 1);
    for (view, need) in guards {
        let view = ctx
            .views
            .element(*view)
            .ok_or("from_mir: guard without array view")?;
        let len = b.use_var(view.len);
        let need = b.ins().iconst(types::I64, *need);
        let holds = b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, len, need);
        let holds = b.ins().uextend(types::I64, holds);
        covered = b.ins().band(covered, holds);
    }
    Ok(covered)
}
