use super::arrays::ElemCodegen;
use super::heap::box_native;
use super::{load_value, new_cell, Ctx};
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_core::ArrayStorage;
use vn_types::cell::{
    class_for, CELL_CLASSES, HEADER_BYTES, INLINE_ARRAY_MAX, MIN_INLINE_ELEMS, STATE_NEEDS_DROP,
};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;
use vn_types::vm_value::{ArrayRepr, KIND_HEAP};

const REPR_BYTES: usize = std::mem::size_of::<ArrayRepr>();

#[derive(Clone, Copy)]
pub(super) enum Shape {
    Array(ArrayStorage),
    Tuple,
}

pub(super) fn emit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    elements: &[ValueId],
    shape: Shape,
) -> Result<Value, String> {
    let kinds: Vec<SlotKind> = elements.iter().map(|v| ctx.mir.value_ty(*v)).collect();
    let raw: Vec<Value> = elements
        .iter()
        .map(|v| load_value(b, ctx, values, *v))
        .collect::<Result<_, _>>()?;
    let Some(storage) = storage_of(shape, &kinds) else {
        return build_slow(b, ctx, &raw, &kinds, shape);
    };
    let repr = ctx.helpers.array_layout.repr_off;
    let data = repr + REPR_BYTES;
    let room = match elements.len() {
        0 => MIN_INLINE_ELEMS,
        len => len,
    };
    let bytes = data + room * storage.elem_bytes();
    let Some(class) = class_for(bytes) else {
        return build_slow(b, ctx, &raw, &kinds, shape);
    };
    let capacity = (CELL_CLASSES[class] - data) / storage.elem_bytes();
    let refuse = (storage == ArrayStorage::Ref)
        .then(|| any_outside_the_heap(b, &raw))
        .flatten();
    new_cell::emit(
        b,
        ctx,
        bytes,
        refuse,
        |b, new| {
            place(b, ctx, new, shape, storage, (elements.len(), capacity));
            for (at, (value, kind)) in raw.iter().zip(&kinds).enumerate() {
                let value = match storage {
                    ArrayStorage::Boxed => box_native(b, *kind, *value),
                    ArrayStorage::Int
                    | ArrayStorage::Float
                    | ArrayStorage::Char
                    | ArrayStorage::Bool
                    | ArrayStorage::Ref
                    | ArrayStorage::I8
                    | ArrayStorage::U8
                    | ArrayStorage::I16
                    | ArrayStorage::U16
                    | ArrayStorage::I32
                    | ArrayStorage::U32
                    | ArrayStorage::F32
                    | ArrayStorage::U64 => *value,
                };
                let slot = data + at * storage.elem_bytes();
                let slot = b.ins().iadd_imm_u(new.at, slot as i64);
                storage.store(b, value, slot);
            }
            Ok(())
        },
        |b| build_slow(b, ctx, &raw, &kinds, shape),
    )
}

fn place(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    new: &new_cell::NewCell,
    shape: Shape,
    storage: ArrayStorage,
    (len, capacity): (usize, usize),
) {
    let lay = &ctx.helpers.array_layout;
    let flags = MemFlagsData::trusted();
    let tag = match shape {
        Shape::Array(_) => lay.array_tag,
        Shape::Tuple => lay.tuple_tag,
    };
    new.stamp_header(b, tag as u8, STATE_NEEDS_DROP);
    let tag = b.ins().iconst(types::I64, tag as i64);
    b.ins().store(flags, tag, new.at, HEADER_BYTES as i32);
    let repr = b.ins().iadd_imm_u(new.at, lay.repr_off as i64);
    b.ins().store(flags, repr, new.at, lay.payload_off as i32);
    let storage = b.ins().iconst(types::I64, i64::from(storage.bits()));
    b.ins().store(flags, storage, repr, lay.disc_off as i32);
    let data = b.ins().iadd_imm_u(repr, REPR_BYTES as i64);
    b.ins().store(flags, data, repr, lay.elems_ptr_off as i32);
    let len = b.ins().iconst(types::I64, len as i64);
    b.ins().store(flags, len, repr, lay.elems_len_off as i32);
    let capacity = b.ins().iconst(types::I64, capacity as i64);
    b.ins()
        .store(flags, capacity, repr, lay.elems_cap_off as i32);
}

fn storage_of(shape: Shape, kinds: &[SlotKind]) -> Option<ArrayStorage> {
    if kinds.len() > INLINE_ARRAY_MAX {
        return None;
    }
    match shape {
        Shape::Array(storage) => kinds
            .iter()
            .all(|kind| storage == ArrayStorage::Boxed || holds(storage, *kind))
            .then_some(storage),
        Shape::Tuple => {
            let first = natural(*kinds.first()?);
            let alike = kinds.iter().all(|kind| natural(*kind) == first);
            Some(if alike { first } else { ArrayStorage::Boxed })
        }
    }
}

fn holds(storage: ArrayStorage, kind: SlotKind) -> bool {
    match storage {
        ArrayStorage::Boxed => true,
        ArrayStorage::Int
        | ArrayStorage::I8
        | ArrayStorage::U8
        | ArrayStorage::I16
        | ArrayStorage::U16
        | ArrayStorage::I32
        | ArrayStorage::U32 => kind == SlotKind::Int,
        ArrayStorage::F32 => kind == SlotKind::F32,
        ArrayStorage::U64
        | ArrayStorage::Float
        | ArrayStorage::Char
        | ArrayStorage::Bool
        | ArrayStorage::Ref => natural(kind) == storage,
    }
}

fn natural(kind: SlotKind) -> ArrayStorage {
    match kind {
        SlotKind::Int => ArrayStorage::Int,
        SlotKind::U64 => ArrayStorage::U64,
        SlotKind::Float => ArrayStorage::Float,
        SlotKind::Bool => ArrayStorage::Bool,
        SlotKind::Char => ArrayStorage::Char,
        SlotKind::Ref => ArrayStorage::Ref,
        SlotKind::F32 | SlotKind::Variant | SlotKind::Str | SlotKind::Dynamic => {
            ArrayStorage::Boxed
        }
    }
}

fn any_outside_the_heap(b: &mut FunctionBuilder, values: &[Value]) -> Option<Value> {
    values
        .iter()
        .map(|value| {
            let (tag, _) = b.ins().isplit(*value);
            b.ins().icmp_imm_u(IntCC::NotEqual, tag, KIND_HEAP as i64)
        })
        .collect::<Vec<_>>()
        .into_iter()
        .reduce(|any, next| b.ins().bor(any, next))
}

fn build_slow(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    raw: &[Value],
    kinds: &[SlotKind],
    shape: Shape,
) -> Result<Value, String> {
    let boxed: Vec<Value> = raw
        .iter()
        .zip(kinds)
        .map(|(value, kind)| box_native(b, *kind, *value))
        .collect();
    let (helper, storage) = match shape {
        Shape::Array(storage) => {
            let bits = b.ins().iconst(types::I64, i64::from(storage.bits()));
            (ctx.helpers.build_array_window, Some(bits))
        }
        Shape::Tuple => (ctx.helpers.build_tuple_window, None),
    };
    super::heap::emit_window_boxed(b, ctx, helper, &boxed, boxed.len(), storage.as_slice())
}
