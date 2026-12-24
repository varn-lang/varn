use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::{load_value, Ctx};

use super::super::emit::{box_bool, box_f64, box_int, call_helper, unbox_f64_coerce, unbox_int};
use vn_types::ssa::ValueId;

pub(super) fn exec_ctx(ctx: &Ctx<'_>) -> Value {
    ctx.exec_ctx
}

pub(super) fn boxed_value(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    v: ValueId,
) -> Result<Value, String> {
    let x = load_value(b, ctx, values, v)?;
    Ok(box_native(b, ctx.mir.value_ty(v), x))
}

pub(super) fn box_native(
    b: &mut FunctionBuilder,
    kind: vn_types::register_meta::SlotKind,
    x: Value,
) -> Value {
    use vn_types::register_meta::SlotKind;
    match kind {
        SlotKind::Int => box_int(b, x),
        SlotKind::U64 => super::super::emit::box_u64(b, x),
        SlotKind::Float => box_f64(b, x),
        SlotKind::F32 => super::super::emit::box_f32(b, x),
        SlotKind::Bool => box_bool(b, x),
        SlotKind::Char => super::super::emit::box_char(b, x),
        SlotKind::Variant => super::super::emit::box_variant(b, x),
        SlotKind::Str | SlotKind::Ref | SlotKind::Dynamic => x,
    }
}

pub(super) fn boxed_parts(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    v: ValueId,
) -> Result<(Value, Value), String> {
    let boxed = boxed_value(b, ctx, values, v)?;
    Ok(b.ins().isplit(boxed))
}

pub(super) fn unbox_dest(
    b: &mut FunctionBuilder,
    dest: vn_types::register_meta::SlotKind,
    boxed: Value,
) -> Result<Value, String> {
    Ok(match dest {
        vn_types::register_meta::SlotKind::Int | vn_types::register_meta::SlotKind::U64 => {
            unbox_int(b, boxed)
        }
        vn_types::register_meta::SlotKind::Float | vn_types::register_meta::SlotKind::F32 => {
            unbox_f64_coerce(b, boxed)
        }
        vn_types::register_meta::SlotKind::Bool => super::super::emit::unbox_bool(b, boxed),
        vn_types::register_meta::SlotKind::Char => super::super::emit::unbox_char(b, boxed),
        vn_types::register_meta::SlotKind::Variant => super::super::emit::unbox_variant(b, boxed),
        vn_types::register_meta::SlotKind::Str
        | vn_types::register_meta::SlotKind::Ref
        | vn_types::register_meta::SlotKind::Dynamic => boxed,
    })
}

pub(super) fn emit_is_array(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
) -> Result<Value, String> {
    let (tag, payload) = boxed_parts(b, ctx, values, operand)?;
    let ectx = exec_ctx(ctx);
    Ok(call_helper(
        b,
        ctx.cc,
        ctx.helpers.is_array,
        &[ectx, tag, payload],
    ))
}

pub(super) fn emit_unary_boxed(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
    helper: usize,
) -> Result<Value, String> {
    let (tag, payload) = boxed_parts(b, ctx, values, operand)?;
    let ectx = exec_ctx(ctx);
    super::exceptions::call_checked(b, ctx, helper, &[ectx, tag, payload])?;
    Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx))
}

pub(super) fn emit_enum_tag(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
) -> Result<Value, String> {
    let (tag, payload) = boxed_parts(b, ctx, values, operand)?;
    let is_variant = b.ins().icmp_imm_u(
        cranelift_codegen::ir::condcodes::IntCC::Equal,
        tag,
        vn_types::vm_value::KIND_ENUM as i64,
    );
    let fast = b.create_block();
    let other = b.create_block();
    let on_heap = b.create_block();
    let in_cell = b.create_block();
    let slow = crate::clif::emit::cold_block(b);
    let cont = b.create_block();
    b.append_block_param(cont, types::I64);
    b.ins().brif(is_variant, fast, &[], other, &[]);

    let flags = cranelift_codegen::ir::MemFlagsData::trusted();
    b.switch_to_block(other);
    let is_heap = b.ins().icmp_imm_u(
        cranelift_codegen::ir::condcodes::IntCC::Equal,
        tag,
        vn_types::vm_value::KIND_HEAP as i64,
    );
    b.ins().brif(is_heap, on_heap, &[], slow, &[]);

    b.switch_to_block(on_heap);
    let cell_kind = b.ins().uload8(
        types::I64,
        flags,
        payload,
        vn_types::cell::HEADER_KIND_OFF as i32,
    );
    let is_cell = b.ins().icmp_imm_u(
        cranelift_codegen::ir::condcodes::IntCC::Equal,
        cell_kind,
        i64::from(vn_types::cell::CELL_KIND_VARIANT),
    );
    b.ins().brif(is_cell, in_cell, &[], slow, &[]);

    b.switch_to_block(in_cell);
    let def = b.ins().load(
        types::I64,
        flags,
        payload,
        (vn_types::cell::HEADER_BYTES + vn_types::value::VARIANT_DEF_OFF) as i32,
    );
    let declared = b.ins().load(
        types::I64,
        flags,
        def,
        vn_types::value::VARIANT_DEF_TAG_OFF as i32,
    );
    b.ins().jump(cont, &[declared.into()]);

    b.switch_to_block(fast);
    let low = b.ins().ireduce(types::I32, payload);
    let wide = b.ins().sextend(types::I64, low);
    b.ins().jump(cont, &[wide.into()]);

    b.switch_to_block(slow);
    let ectx = exec_ctx(ctx);
    super::exceptions::call_checked(b, ctx, ctx.helpers.get_enum_tag, &[ectx, tag, payload])?;
    let boxed = crate::clif::emit::load_native_result(b, ctx.helpers, ectx);
    let from_helper = unbox_int(b, boxed);
    b.ins().jump(cont, &[from_helper.into()]);

    b.switch_to_block(cont);
    Ok(b.block_params(cont)[0])
}

pub(super) fn emit_str_concat(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    lhs: ValueId,
    rhs: ValueId,
) -> Result<Value, String> {
    let (at, ap) = boxed_parts(b, ctx, values, lhs)?;
    let (bt, bp) = boxed_parts(b, ctx, values, rhs)?;
    let ectx = exec_ctx(ctx);
    super::exceptions::call_checked(b, ctx, ctx.helpers.str_concat, &[ectx, at, ap, bt, bp])?;
    Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx))
}

pub(super) fn emit_build_str(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    parts: &[ValueId],
) -> Result<Value, String> {
    let vals: Vec<Value> = parts
        .iter()
        .map(|v| boxed_value(b, ctx, values, *v))
        .collect::<Result<_, _>>()?;
    emit_window_boxed(b, ctx, ctx.helpers.build_str, &vals, vals.len(), &[])
}

pub(super) fn emit_build_array(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    elements: &[ValueId],
    storage: vn_core::ArrayStorage,
) -> Result<Value, String> {
    let vals: Vec<Value> = elements
        .iter()
        .map(|v| boxed_value(b, ctx, values, *v))
        .collect::<Result<_, _>>()?;
    let storage_bits = b.ins().iconst(types::I64, storage.bits() as i64);
    emit_window_boxed(
        b,
        ctx,
        ctx.helpers.build_array_window,
        &vals,
        vals.len(),
        &[storage_bits],
    )
}

pub(super) fn emit_build_map(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    pairs: &[(ValueId, ValueId)],
) -> Result<Value, String> {
    let mut vals = Vec::with_capacity(pairs.len() * 2);
    for (k, v) in pairs {
        vals.push(boxed_value(b, ctx, values, *k)?);
        vals.push(boxed_value(b, ctx, values, *v)?);
    }
    emit_window_boxed(
        b,
        ctx,
        ctx.helpers.build_map_window,
        &vals,
        pairs.len(),
        &[],
    )
}

pub(super) fn emit_window_boxed(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    helper: usize,
    vals: &[Value],
    count: usize,
    extra: &[Value],
) -> Result<Value, String> {
    let ectx = exec_ctx(ctx);
    let addr = super::call::scratch_addr(b, ctx, vals.len().max(1));
    for (i, v) in vals.iter().enumerate() {
        b.ins().store(
            cranelift_codegen::ir::MemFlagsData::trusted(),
            *v,
            addr,
            (i * 16) as i32,
        );
    }
    let count_v = b.ins().iconst(types::I64, count as i64);
    let mut args = vec![ectx, addr, count_v];
    args.extend_from_slice(extra);
    super::exceptions::call_checked(b, ctx, helper, &args)?;
    Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx))
}

pub(super) fn unbox_checked(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    dest: vn_types::register_meta::SlotKind,
    boxed: Value,
) -> Result<Value, String> {
    let Some(conv) = dest.checked_conversion() else {
        return Ok(boxed);
    };
    let checked = super::numeric::convert_boxed(b, ctx, boxed, conv)?;
    unbox_dest(b, dest, checked)
}
