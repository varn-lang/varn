use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_core::ArrayStorage;
use vn_types::mir::{HeldElements, MirTy, RefShape};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;
use vn_types::vm_value::{ArrayRepr, KIND_HEAP};

use super::super::emit::{
    array_disc, emit_array_payload, unbox_bool, unbox_char, unbox_float, unbox_int,
};
use super::{heap, load_value, Ctx};
use crate::clif::emit::cold_block;

const ELEMENT_OFF: usize = ArrayRepr::ELEMENT_OFF;

pub(super) trait ElemCodegen {
    fn scale(self) -> i64;
    fn load(self, b: &mut FunctionBuilder, addr: Value) -> Value;
    fn store(self, b: &mut FunctionBuilder, v: Value, addr: Value);
    fn widened_ty(self) -> types::Type;
    fn unbox_elem(self, b: &mut FunctionBuilder, v: Value) -> Value;
}

impl ElemCodegen for ArrayStorage {
    fn scale(self) -> i64 {
        i64::from(self.elem_shift())
    }

    fn load(self, b: &mut FunctionBuilder, addr: Value) -> Value {
        let m = cranelift_codegen::ir::MemFlagsData::trusted();
        match self {
            ArrayStorage::Bool | ArrayStorage::U8 => b.ins().uload8(types::I64, m, addr, 0),
            ArrayStorage::I8 => b.ins().sload8(types::I64, m, addr, 0),
            ArrayStorage::U16 => b.ins().uload16(types::I64, m, addr, 0),
            ArrayStorage::I16 => b.ins().sload16(types::I64, m, addr, 0),
            ArrayStorage::Char | ArrayStorage::U32 => b.ins().uload32(m, addr, 0),
            ArrayStorage::I32 => b.ins().sload32(m, addr, 0),
            ArrayStorage::F32 => {
                let narrow = b.ins().load(types::F32, m, addr, 0);
                b.ins().fpromote(types::F64, narrow)
            }
            ArrayStorage::Ref => {
                let raw = b.ins().load(types::I64, m, addr, 0);
                let tag = b.ins().iconst(types::I64, KIND_HEAP as i64);
                b.ins().iconcat(tag, raw)
            }
            ArrayStorage::Int | ArrayStorage::U64 | ArrayStorage::Float | ArrayStorage::Boxed => {
                b.ins().load(self.widened_ty(), m, addr, 0)
            }
        }
    }

    fn store(self, b: &mut FunctionBuilder, v: Value, addr: Value) {
        let m = cranelift_codegen::ir::MemFlagsData::trusted();
        match self {
            ArrayStorage::Bool | ArrayStorage::I8 | ArrayStorage::U8 => {
                b.ins().istore8(m, v, addr, 0);
            }
            ArrayStorage::I16 | ArrayStorage::U16 => {
                b.ins().istore16(m, v, addr, 0);
            }
            ArrayStorage::Char | ArrayStorage::I32 | ArrayStorage::U32 => {
                b.ins().istore32(m, v, addr, 0);
            }
            ArrayStorage::F32 => {
                let narrow = b.ins().fdemote(types::F32, v);
                b.ins().store(m, narrow, addr, 0);
            }
            ArrayStorage::Ref => {
                let raw = if b.func.dfg.value_type(v) == types::I128 {
                    b.ins().isplit(v).1
                } else {
                    v
                };
                b.ins().store(m, raw, addr, 0);
            }
            ArrayStorage::Int | ArrayStorage::U64 | ArrayStorage::Float | ArrayStorage::Boxed => {
                b.ins().store(m, v, addr, 0);
            }
        }
    }

    fn widened_ty(self) -> types::Type {
        match self.widened() {
            ArrayStorage::Int | ArrayStorage::U64 | ArrayStorage::Char | ArrayStorage::Bool => {
                types::I64
            }
            ArrayStorage::Float => types::F64,
            ArrayStorage::Ref | ArrayStorage::Boxed => types::I128,
            ArrayStorage::I8
            | ArrayStorage::U8
            | ArrayStorage::I16
            | ArrayStorage::U16
            | ArrayStorage::I32
            | ArrayStorage::U32
            | ArrayStorage::F32 => unreachable!("widened storage is never narrow"),
        }
    }

    fn unbox_elem(self, b: &mut FunctionBuilder, v: Value) -> Value {
        match self {
            ArrayStorage::Int
            | ArrayStorage::I8
            | ArrayStorage::U8
            | ArrayStorage::I16
            | ArrayStorage::U16
            | ArrayStorage::I32
            | ArrayStorage::U32
            | ArrayStorage::U64 => unbox_int(b, v),
            ArrayStorage::Float | ArrayStorage::F32 => unbox_float(b, v),
            ArrayStorage::Char => unbox_char(b, v),
            ArrayStorage::Bool => unbox_bool(b, v),
            ArrayStorage::Ref | ArrayStorage::Boxed => v,
        }
    }
}

pub(super) fn poppable(ctx: &Ctx<'_>, array: ValueId) -> Option<ArrayStorage> {
    let MirTy::Ref {
        shape: RefShape::Array(HeldElements { storage, .. }),
        ..
    } = ctx.mir.values[array.0 as usize].ty
    else {
        return None;
    };
    match storage {
        ArrayStorage::Boxed
        | ArrayStorage::Int
        | ArrayStorage::Float
        | ArrayStorage::Char
        | ArrayStorage::Bool
        | ArrayStorage::Ref => Some(storage),
        ArrayStorage::I8
        | ArrayStorage::U8
        | ArrayStorage::I16
        | ArrayStorage::U16
        | ArrayStorage::I32
        | ArrayStorage::U32
        | ArrayStorage::F32
        | ArrayStorage::U64 => None,
    }
}

pub(super) fn emit_pop(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    array: Value,
    storage: ArrayStorage,
    general: impl FnOnce(&mut FunctionBuilder) -> Result<Value, String>,
) -> Result<Value, String> {
    let lay = &ctx.helpers.array_layout;
    let flags = cranelift_codegen::ir::MemFlagsData::trusted();
    let slow = cold_block(b);
    let filled = b.create_block();
    let plain = b.create_block();
    let merge = b.create_block();
    let popped = b.append_block_param(merge, types::I128);
    let payload = emit_array_payload(b, array, lay, slow);
    let disc = array_disc(b, payload, lay);
    let known = b
        .ins()
        .icmp_imm_u(IntCC::Equal, disc, i64::from(storage.bits()));
    let element = b.ins().uload32(flags, payload, ELEMENT_OFF as i32);
    let untyped = b.ins().icmp_imm_u(IntCC::Equal, element, 0);
    let direct = b.ins().band(known, untyped);
    b.ins().brif(direct, plain, &[], slow, &[]);

    b.switch_to_block(plain);
    let len = b
        .ins()
        .load(types::I64, flags, payload, lay.elems_len_off as i32);
    b.ins().brif(len, filled, &[], slow, &[]);

    b.switch_to_block(filled);
    let left = b.ins().iadd_imm_s(len, -1);
    b.ins()
        .store(flags, left, payload, lay.elems_len_off as i32);
    let data = b
        .ins()
        .load(types::I64, flags, payload, lay.elems_ptr_off as i32);
    let offset = b.ins().ishl_imm_u(left, storage.scale());
    let at = b.ins().iadd(data, offset);
    let last = storage.load(b, at);
    let last = heap::box_native(b, slot_of(storage), last);
    b.ins().jump(merge, &[last.into()]);

    b.switch_to_block(slow);
    let asked = general(b)?;
    b.ins().jump(merge, &[asked.into()]);

    b.switch_to_block(merge);
    Ok(popped)
}

fn slot_of(storage: ArrayStorage) -> SlotKind {
    match storage {
        ArrayStorage::Int
        | ArrayStorage::I8
        | ArrayStorage::U8
        | ArrayStorage::I16
        | ArrayStorage::U16
        | ArrayStorage::I32
        | ArrayStorage::U32 => SlotKind::Int,
        ArrayStorage::U64 => SlotKind::U64,
        ArrayStorage::Float => SlotKind::Float,
        ArrayStorage::F32 => SlotKind::F32,
        ArrayStorage::Char => SlotKind::Char,
        ArrayStorage::Bool => SlotKind::Bool,
        ArrayStorage::Ref => SlotKind::Ref,
        ArrayStorage::Boxed => SlotKind::Dynamic,
    }
}

pub(super) fn emit_push(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    array: ValueId,
    value: ValueId,
) -> Result<(), String> {
    let elem = ctx.mir.elem_storage(value);
    let barrier_free = elem.stores_without_barrier();
    let holds_refs = matches!(
        ctx.mir.values[array.0 as usize].ty,
        MirTy::Ref {
            shape: RefShape::Array(HeldElements {
                storage: ArrayStorage::Ref,
                ..
            }),
            ..
        }
    );
    let src = if barrier_free {
        elem
    } else if holds_refs {
        ArrayStorage::Ref
    } else {
        ArrayStorage::Boxed
    };
    let exec_ctx = heap::exec_ctx(ctx);
    let raw = if barrier_free {
        load_value(b, ctx, values, value)?
    } else {
        heap::boxed_value(b, ctx, values, value)?
    };
    let slow = cold_block(b);
    let merge = b.create_block();
    let lay = &ctx.helpers.array_layout;
    let m = cranelift_codegen::ir::MemFlagsData::trusted();

    let obj = heap::boxed_value(b, ctx, values, array)?;
    let payload = emit_array_payload(b, obj, lay, slow);
    let disc = array_disc(b, payload, lay);
    let typed = b.create_block();
    let is_match = b
        .ins()
        .icmp_imm_u(IntCC::Equal, disc, i64::from(src.bits()));
    b.ins().brif(is_match, typed, &[], slow, &[]);

    b.switch_to_block(typed);
    let len = b
        .ins()
        .load(types::I64, m, payload, lay.elems_len_off as i32);
    let owned_and_cap = b
        .ins()
        .load(types::I64, m, payload, lay.elems_cap_off as i32);
    let cap = b
        .ins()
        .band_imm_u(owned_and_cap, !(lay.elems_owned_bit as i64));
    let has_room = b.ins().icmp(IntCC::UnsignedLessThan, len, cap);
    let store = b.create_block();
    b.ins().brif(has_room, store, &[], slow, &[]);

    b.switch_to_block(store);
    if !barrier_free {
        let cell = b.ins().isplit(obj).1;
        let free = super::super::emit::is_past_the_barrier(b, cell, lay);
        let filled = b.ins().icmp_imm_u(IntCC::NotEqual, len, 0);
        let fits = b
            .ins()
            .icmp_imm_u(IntCC::UnsignedLessThan, len, vn_core::MAX_ARRAY_LEN as i64);
        let inline = b.ins().band(free, filled);
        let mut inline = b.ins().band(inline, fits);
        if holds_refs {
            let tag = b.ins().isplit(raw).0;
            let kind = b.ins().band_imm_u(tag, super::super::emit::KIND_MASK);
            let referenced = b
                .ins()
                .icmp_imm_u(IntCC::Equal, kind, super::super::emit::HEAP_KIND);
            inline = b.ins().band(inline, referenced);
        }
        let boxed = b.create_block();
        b.ins().brif(inline, boxed, &[], slow, &[]);
        b.switch_to_block(boxed);
    }
    let data = b
        .ins()
        .load(types::I64, m, payload, lay.elems_ptr_off as i32);
    let off = b.ins().ishl_imm_u(len, src.scale());
    let addr = b.ins().iadd(data, off);
    src.store(b, raw, addr);
    let grown = b.ins().iadd_imm_s(len, 1);
    b.ins().store(m, grown, payload, lay.elems_len_off as i32);
    b.ins().jump(merge, &[]);

    b.switch_to_block(slow);
    let (at, ap) = heap::boxed_parts(b, ctx, values, array)?;
    let (vt, vp) = heap::boxed_parts(b, ctx, values, value)?;
    super::exceptions::call_checked(b, ctx, ctx.helpers.array_push, &[exec_ctx, at, ap, vt, vp])?;
    super::store::drop_home_addrs(ctx);
    b.ins().jump(merge, &[]);

    b.switch_to_block(merge);
    Ok(())
}
