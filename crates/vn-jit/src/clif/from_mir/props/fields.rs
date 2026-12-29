use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::fields::{
    instance_base, load_compact, store_compact, store_compact_native, FieldIo,
};
use super::super::heap::{boxed_value, exec_ctx};
use super::super::store::{load_value, Out};
use super::super::Ctx;
use vn_types::ssa::ValueId;

fn field_io<'a>(
    b: &mut FunctionBuilder,
    ctx: &'a Ctx<'_>,
    object: ValueId,
) -> Result<FieldIo<'a>, String> {
    let (landing, err_ret) = ctx.exits(b);
    Ok(FieldIo {
        helpers: ctx.helpers,
        cc: ctx.cc,
        exec_ctx: exec_ctx(ctx),
        landing,
        err_ret,
        site: super::super::exceptions::site(ctx),
        trusted_instance: ctx.mir.value_ty(object) == vn_types::register_meta::SlotKind::Ref,
    })
}
fn holds_scalar(
    field: Option<vn_core::FieldKind>,
    dest: vn_types::register_meta::SlotKind,
) -> bool {
    use vn_core::layout::{ScalarRepr, TypeLayout};
    use vn_types::register_meta::SlotKind;
    matches!(
        (dest, TypeLayout::of_field(field).repr),
        (SlotKind::Int, ScalarRepr::I64)
            | (SlotKind::U64, ScalarRepr::U64)
            | (SlotKind::Float, ScalarRepr::F64)
            | (SlotKind::F32, ScalarRepr::F32)
            | (SlotKind::Int, ScalarRepr::Narrow(_))
            | (SlotKind::Bool, ScalarRepr::Bool)
            | (SlotKind::Char, ScalarRepr::Char)
            | (SlotKind::Variant, ScalarRepr::Variant)
    )
}

fn field_trusts_dest(
    field: Option<vn_core::FieldKind>,
    dest: vn_types::register_meta::SlotKind,
) -> bool {
    use vn_core::RuntimeKind as K;
    use vn_types::register_meta::SlotKind;
    let Some(vn_core::FieldKind {
        kind,
        nullable: false,
    }) = field
    else {
        return false;
    };
    match kind {
        K::Str => dest == SlotKind::Str,
        K::Array
        | K::Map
        | K::Set
        | K::Tuple
        | K::Object
        | K::Class
        | K::Function
        | K::Opaque
        | K::BigInt
        | K::Decimal
        | K::Range
        | K::Bytes
        | K::Enum
        | K::Task
        | K::TaskHandle
        | K::GeneratorCursor
        | K::AsyncGeneratorCursor => dest == SlotKind::Ref,
        K::Null
        | K::Bool
        | K::Int
        | K::Float
        | K::F32
        | K::Char
        | K::Variant
        | K::U64
        | K::I8
        | K::I16
        | K::I32
        | K::U8
        | K::U16
        | K::U32
        | K::Unique => false,
    }
}

pub(crate) fn emit_get_fixed_field(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    slot: u16,
    offset: u32,
    access: vn_core::FieldAccess,
    dest: Option<ValueId>,
) -> Result<Out, String> {
    let obj = boxed_value(b, ctx, values, object)?;
    if let (Some(d), vn_core::FieldAccess::Compact(tag)) = (dest, access)
        && holds_scalar(tag, ctx.mir.value_ty(d))
    {
        let v = emit_get_fixed_field_native(
            b,
            ctx,
            object,
            obj,
            offset,
            tag,
            slot,
            ctx.mir.value_ty(d),
        )?;
        return Ok(Out::Native(v));
    }
    if let vn_core::FieldAccess::Compact(kind) = access {
        let io = field_io(b, ctx, object)?;
        let loaded = load_compact(b, &io, obj, offset, kind, slot as usize);
        let trusted = dest.is_some_and(|d| field_trusts_dest(kind, ctx.mir.value_ty(d)));
        return Ok(if trusted {
            Out::Trusted(loaded)
        } else {
            Out::Boxed(loaded)
        });
    }
    let Some(kind) = slot_of_a_cell(ctx.mir, object, access) else {
        return Ok(Out::Boxed(emit_get_slot_call(b, ctx, obj, slot)?));
    };
    let (base, at) = cell_slot(b, ctx, obj, usize::from(slot), access);
    let held = dest.map_or(vn_types::register_meta::SlotKind::Dynamic, |d| {
        ctx.mir.value_ty(d)
    });
    let flags = cranelift_codegen::ir::MemFlagsData::trusted();
    if holds_scalar(kind, held) {
        let payload = at + vn_types::VmValue::PAYLOAD_OFF;
        let ty = native_ty(held);
        return Ok(Out::Native(b.ins().load(ty, flags, base, payload as i32)));
    }
    let loaded = b.ins().load(types::I128, flags, base, at as i32);
    Ok(if field_trusts_dest(kind, held) {
        Out::Trusted(loaded)
    } else {
        Out::Boxed(loaded)
    })
}

fn slot_of_a_cell(
    mir: &vn_types::mir::MirProto,
    object: ValueId,
    access: vn_core::FieldAccess,
) -> Option<Option<vn_core::FieldKind>> {
    use vn_core::FieldAccess;
    use vn_types::mir::{MirTy, RefShape};
    match access {
        FieldAccess::Record(kind) | FieldAccess::Tuple(kind) => Some(kind),
        FieldAccess::Variant(kind) => matches!(
            mir.values[object.0 as usize].ty,
            MirTy::Ref {
                shape: RefShape::EnumCell,
                ..
            }
        )
        .then_some(kind),
        FieldAccess::Slot | FieldAccess::Compact(_) => None,
    }
}

pub(crate) fn reads_a_plain_slot(
    mir: &vn_types::mir::MirProto,
    object: ValueId,
    access: vn_core::FieldAccess,
    dest: Option<ValueId>,
) -> bool {
    let held = dest.map_or(vn_types::register_meta::SlotKind::Dynamic, |d| {
        mir.value_ty(d)
    });
    slot_of_a_cell(mir, object, access).is_some_and(|kind| {
        held == vn_types::register_meta::SlotKind::Dynamic
            || holds_scalar(kind, held)
            || field_trusts_dest(kind, held)
    })
}

fn native_ty(held: vn_types::register_meta::SlotKind) -> cranelift_codegen::ir::Type {
    use vn_types::register_meta::SlotKind;
    match held {
        SlotKind::Float | SlotKind::F32 => types::F64,
        SlotKind::Int | SlotKind::U64 | SlotKind::Bool | SlotKind::Char | SlotKind::Variant => {
            types::I64
        }
        SlotKind::Str | SlotKind::Ref | SlotKind::Dynamic => types::I128,
    }
}

fn cell_slot(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    obj: Value,
    slot: usize,
    access: vn_core::FieldAccess,
) -> (Value, usize) {
    use vn_core::FieldAccess;
    match access {
        FieldAccess::Record(_) => {
            let layout = &ctx.helpers.object_layout;
            let (_, cell) = b.ins().isplit(obj);
            (cell, layout.data_off + layout.values_off + slot * 16)
        }
        FieldAccess::Tuple(_) => {
            let layout = &ctx.helpers.array_layout;
            let repr = crate::clif::emit::trusted_array_payload(b, obj, layout);
            let elements = b.ins().load(
                types::I64,
                cranelift_codegen::ir::MemFlagsData::trusted(),
                repr,
                layout.elems_ptr_off as i32,
            );
            (elements, slot * 16)
        }
        FieldAccess::Variant(_) | FieldAccess::Slot | FieldAccess::Compact(_) => {
            let (_, cell) = b.ins().isplit(obj);
            (cell, vn_types::value::variant_slot_off(slot))
        }
    }
}

fn emit_get_slot_call(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    obj: Value,
    slot: u16,
) -> Result<Value, String> {
    let (ot, op) = b.ins().isplit(obj);
    let ectx = exec_ctx(ctx);
    let slot_v = b.ins().iconst(types::I64, slot as i64);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.get_fixed_field,
        &[ectx, ot, op, slot_v],
    )?;
    Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx))
}

fn emit_set_slot_call(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    obj: Value,
    val: Value,
    slot: u16,
) -> Result<(), String> {
    let (ot, op) = b.ins().isplit(obj);
    let (vt, vp) = b.ins().isplit(val);
    let ectx = exec_ctx(ctx);
    let slot_v = b.ins().iconst(types::I64, slot as i64);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.set_fixed_field,
        &[ectx, ot, op, slot_v, vt, vp],
    )
}

fn emit_get_fixed_field_native(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    object: ValueId,
    obj: Value,
    offset: u32,
    tag: Option<vn_core::FieldKind>,
    slot: u16,
    dest: vn_types::register_meta::SlotKind,
) -> Result<Value, String> {
    use super::super::heap::unbox_dest;
    use vn_core::layout::{ScalarRepr, TypeLayout};
    let h = ctx.helpers;
    let ectx = exec_ctx(ctx);
    let merge_ty = match dest {
        vn_types::register_meta::SlotKind::Float | vn_types::register_meta::SlotKind::F32 => {
            types::F64
        }
        vn_types::register_meta::SlotKind::Int
        | vn_types::register_meta::SlotKind::U64
        | vn_types::register_meta::SlotKind::Bool
        | vn_types::register_meta::SlotKind::Char
        | vn_types::register_meta::SlotKind::Str
        | vn_types::register_meta::SlotKind::Ref
        | vn_types::register_meta::SlotKind::Variant
        | vn_types::register_meta::SlotKind::Dynamic => types::I64,
    };
    let io = field_io(b, ctx, object)?;
    let slow = io.not_an_instance(b);
    let data_base = instance_base(b, &io, obj, slow);
    let off = offset as i32;
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let v = match TypeLayout::of_field(tag).repr {
        ScalarRepr::I64 | ScalarRepr::U64 => b.ins().load(types::I64, m, data_base, off),
        ScalarRepr::F64 => b.ins().load(types::F64, m, data_base, off),
        ScalarRepr::Narrow(width) => crate::clif::emit::load_narrow(b, m, data_base, off, width),
        ScalarRepr::F32 => {
            let narrow = b.ins().load(types::F32, m, data_base, off);
            b.ins().fpromote(types::F64, narrow)
        }
        ScalarRepr::Bool => {
            let b8 = b.ins().load(types::I8, m, data_base, off);
            b.ins().uextend(types::I64, b8)
        }
        ScalarRepr::Char => b.ins().uload32(m, data_base, off),
        ScalarRepr::Variant => b.ins().load(types::I64, m, data_base, off),
        ScalarRepr::NullableBool
        | ScalarRepr::NullableChar
        | ScalarRepr::NullableNarrow(_)
        | ScalarRepr::NullableF32
        | ScalarRepr::Ref
        | ScalarRepr::Boxed => {
            return Err("from_mir: native field read of a non-scalar repr".into());
        }
    };
    let Some(slow) = slow else {
        return Ok(v);
    };
    let cont = b.create_block();
    b.append_block_param(cont, merge_ty);
    b.ins().jump(cont, &[v.into()]);
    b.switch_to_block(slow);
    let (ot, op) = b.ins().isplit(obj);
    let slot_v = b.ins().iconst(types::I64, slot as i64);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        h.get_fixed_field,
        &[ectx, ot, op, slot_v],
    )?;
    let boxed = crate::clif::emit::load_native_result(b, h, ectx);
    let back = unbox_dest(b, dest, boxed)?;
    b.ins().jump(cont, &[back.into()]);
    b.switch_to_block(cont);
    Ok(b.block_params(cont)[0])
}
pub(crate) fn stage_unwind(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    dest: Option<ValueId>,
) -> Result<(), String> {
    let stores = dest.map_or(&[][..], |dest| ctx.mir.unwind_at(dest));
    let mut staged = Vec::with_capacity(stores.len());
    for store in stores {
        let object = boxed_value(b, ctx, values, store.object)?;
        let value = load_value(b, ctx, values, store.value)?;
        staged.push((*store, object, value));
    }
    *ctx.unwind.borrow_mut() = staged;
    Ok(())
}

pub(crate) fn emit_unwind(b: &mut FunctionBuilder, ctx: &Ctx<'_>) {
    use vn_core::FieldAccess;
    for &(store, object, value) in ctx.unwind.borrow().iter() {
        let FieldAccess::Compact(kind) = store.access else {
            continue;
        };
        let Ok(io) = field_io(b, ctx, store.object) else {
            continue;
        };
        let vk = ctx.mir.value_ty(store.value);
        let slot = store.slot as usize;
        store_compact_native(b, &io, object, value, vk, store.offset, kind, slot);
    }
}

pub(crate) fn stores_in_place(
    field: Option<vn_core::FieldKind>,
    value: vn_types::register_meta::SlotKind,
) -> bool {
    use vn_core::layout::{ScalarRepr, TypeLayout};
    use vn_types::register_meta::SlotKind;
    matches!(
        (value, TypeLayout::of_field(field).repr),
        (SlotKind::Int, ScalarRepr::I64)
            | (SlotKind::U64, ScalarRepr::U64)
            | (SlotKind::Bool, ScalarRepr::Bool)
            | (SlotKind::Char, ScalarRepr::Char)
            | (SlotKind::Variant, ScalarRepr::Variant)
            | (SlotKind::Bool, ScalarRepr::NullableBool)
            | (SlotKind::Char, ScalarRepr::NullableChar)
            | (SlotKind::Bool, ScalarRepr::I64)
            | (SlotKind::Int, ScalarRepr::Bool)
            | (SlotKind::Float, ScalarRepr::F64)
            | (SlotKind::F32, ScalarRepr::F32)
            | (SlotKind::Int, ScalarRepr::Narrow(_))
            | (SlotKind::Int, ScalarRepr::F64)
    )
}

pub(crate) fn emit_set_fixed_field(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    value: ValueId,
    slot: u16,
    offset: u32,
    access: vn_core::FieldAccess,
) -> Result<(), String> {
    let obj = boxed_value(b, ctx, values, object)?;
    let vk = ctx.mir.value_ty(value);
    let kind = match access {
        vn_core::FieldAccess::Compact(kind) => kind,
        vn_core::FieldAccess::Slot
        | vn_core::FieldAccess::Variant(_)
        | vn_core::FieldAccess::Tuple(_)
        | vn_core::FieldAccess::Record(_) => {
            let val = boxed_value(b, ctx, values, value)?;
            return emit_set_slot_call(b, ctx, obj, val, slot);
        }
    };
    if stores_in_place(kind, vk) {
        let raw = load_value(b, ctx, values, value)?;
        let io = field_io(b, ctx, object)?;
        store_compact_native(b, &io, obj, raw, vk, offset, kind, slot as usize);
        return Ok(());
    }
    let val = boxed_value(b, ctx, values, value)?;
    let io = field_io(b, ctx, object)?;
    store_compact(b, &io, obj, val, offset, kind, slot as usize);
    Ok(())
}
