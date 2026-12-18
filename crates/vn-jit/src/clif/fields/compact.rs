use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, Value};
use cranelift_codegen::isa::CallConv;
use cranelift_frontend::{FunctionBuilder, Variable};
use vn_core::layout::{
    ScalarRepr, TypeLayout, COMPACT_BOOL_NULL, COMPACT_CHAR_NULL, COMPACT_F32_NULL,
    COMPACT_NARROW_NULL, COMPACT_REF_NULL, COMPACT_VARIANT_NULL,
};
use vn_types::register_meta::SlotKind;
use vn_types::vm_value::{
    KIND_BOOL, KIND_CHAR, KIND_ENUM, KIND_F32, KIND_HEAP, KIND_INT, KIND_NULL,
};

use super::super::emit::{self, call_helper_void, unbox_f64_coerce};
use vn_jit_image::JitHelpers;

pub(crate) struct FieldIo<'a> {
    pub helpers: &'a JitHelpers,
    pub cc: CallConv,
    pub exec_ctx: Value,
    pub landing: Option<Block>,
    pub err_ret: Option<Block>,
    pub site: Option<emit::SiteStore>,

    pub trusted_instance: bool,
}

fn call_checked_void(b: &mut FunctionBuilder, io: &FieldIo, helper: usize, args: &[Value]) {
    use cranelift_codegen::ir::MemFlagsData;
    if let Some(site) = &io.site {
        emit::store_site(b, io.exec_ctx, site);
    }
    let zero = b.ins().iconst(types::I64, 0);
    b.ins().store(
        MemFlagsData::trusted(),
        zero,
        io.exec_ctx,
        io.helpers.jit_error_flag_offset as i32,
    );
    call_helper_void(b, io.cc, helper, args);
    let flag = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        io.exec_ctx,
        io.helpers.jit_error_flag_offset as i32,
    );
    let cont = b.create_block();
    match (io.landing, io.err_ret) {
        (Some(t), _) => {
            let err_blk = cold_block(b);
            b.ins().brif(flag, err_blk, &[], cont, &[]);
            b.switch_to_block(err_blk);
            let boxed = crate::clif::emit::load_native_result(b, io.helpers, io.exec_ctx);
            b.declare_value_needs_stack_map(boxed);
            b.ins().store(
                MemFlagsData::trusted(),
                zero,
                io.exec_ctx,
                io.helpers.jit_error_flag_offset as i32,
            );
            b.ins().jump(t, &[boxed.into()]);
            b.switch_to_block(cont);
        }
        (None, Some(e)) => {
            b.ins().brif(flag, e, &[], cont, &[]);
            b.switch_to_block(cont);
        }
        (None, None) => {}
    }
}

pub(crate) fn cached_base(
    b: &mut FunctionBuilder,
    var: Option<Variable>,
    io: &FieldIo,
    obj: Value,
    slow: Block,
) -> Value {
    if io.trusted_instance {
        return emit::trusted_instance_payload(b, obj);
    }
    let Some(var) = var else {
        return emit::emit_instance_payload(b, obj, &io.helpers.array_layout, slow);
    };
    let cached = b.use_var(var);
    let ready = b.create_block();
    b.append_block_param(ready, types::I64);
    let miss = b.create_block();
    let hit = b.ins().icmp_imm_u(IntCC::NotEqual, cached, 0);
    b.ins().brif(hit, ready, &[cached.into()], miss, &[]);
    b.switch_to_block(miss);
    let base = emit::emit_instance_payload(b, obj, &io.helpers.array_layout, slow);
    b.def_var(var, base);
    b.ins().jump(ready, &[base.into()]);
    b.switch_to_block(ready);
    b.block_params(ready)[0]
}

pub(crate) fn load_compact(
    b: &mut FunctionBuilder,
    io: &FieldIo,
    instance_var: Option<Variable>,
    obj: Value,
    offset: u32,
    tag: Option<vn_core::FieldKind>,
    slot: usize,
) -> Value {
    let slow = cold_block(b);
    let cont = b.create_block();
    b.append_block_param(cont, types::I128);

    let data_base = cached_base(b, instance_var, io, obj, slow);
    let off = offset as i32;
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let pair = match TypeLayout::of_field(tag).repr {
        ScalarRepr::Bool => {
            let b8 = b.ins().load(types::I8, m, data_base, off);
            let v = b.ins().uextend(types::I64, b8);
            emit::box_bool(b, v)
        }
        ScalarRepr::NullableBool => {
            let b8 = b.ins().load(types::I8, m, data_base, off);
            emit::box_niche(b, b8, i64::from(COMPACT_BOOL_NULL), KIND_BOOL)
        }
        ScalarRepr::Char => {
            let v = b.ins().uload32(m, data_base, off);
            emit::box_char(b, v)
        }
        ScalarRepr::NullableChar => {
            let v = b.ins().uload32(m, data_base, off);
            emit::box_niche(b, v, i64::from(COMPACT_CHAR_NULL), KIND_CHAR)
        }
        ScalarRepr::I64 => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_int(b, v)
        }
        ScalarRepr::U64 => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_u64(b, v)
        }
        ScalarRepr::F64 => {
            let f = b.ins().load(types::F64, m, data_base, off);
            emit::box_f64(b, f)
        }
        ScalarRepr::F32 => {
            let narrow = b.ins().load(types::F32, m, data_base, off);
            let wide = b.ins().fpromote(types::F64, narrow);
            emit::box_f32(b, wide)
        }
        ScalarRepr::NullableF32 => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_niche(b, v, COMPACT_F32_NULL as i64, KIND_F32)
        }
        ScalarRepr::Narrow(width) => {
            let v = emit::load_narrow(b, m, data_base, off, width);
            emit::box_int(b, v)
        }
        ScalarRepr::NullableNarrow(_) => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_niche(b, v, COMPACT_NARROW_NULL, KIND_INT)
        }
        ScalarRepr::Variant => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_niche(b, v, COMPACT_VARIANT_NULL as i64, KIND_ENUM)
        }
        ScalarRepr::Ref => {
            let raw = b.ins().load(types::I64, m, data_base, off);
            let is_null = b
                .ins()
                .icmp_imm_u(IntCC::Equal, raw, COMPACT_REF_NULL as i64);
            let null_tag = b.ins().iconst(types::I64, KIND_NULL as i64);
            let heap_tag = b.ins().iconst(types::I64, KIND_HEAP as i64);
            let zero = b.ins().iconst(types::I64, 0);
            let tag_v = b.ins().select(is_null, null_tag, heap_tag);
            let payload = b.ins().select(is_null, zero, raw);
            b.ins().iconcat(tag_v, payload)
        }
        ScalarRepr::Boxed => b.ins().load(types::I128, m, data_base, off),
    };
    b.ins().jump(cont, &[pair.into()]);

    b.switch_to_block(slow);
    let (obj_tag, obj_payload) = b.ins().isplit(obj);
    let slot_v = b.ins().iconst(types::I64, slot as i64);
    call_checked_void(
        b,
        io,
        io.helpers.get_fixed_field,
        &[io.exec_ctx, obj_tag, obj_payload, slot_v],
    );
    let res = crate::clif::emit::load_native_result(b, io.helpers, io.exec_ctx);
    b.ins().jump(cont, &[res.into()]);

    b.switch_to_block(cont);
    b.block_params(cont)[0]
}
pub(crate) fn store_compact_native(
    b: &mut FunctionBuilder,
    io: &FieldIo,
    instance_var: Option<Variable>,
    obj: Value,
    native: Value,
    value: SlotKind,
    offset: u32,
    tag: Option<vn_core::FieldKind>,
    slot: usize,
) {
    let slow = cold_block(b);
    let cont = b.create_block();

    let (obj_tag, obj_payload) = b.ins().isplit(obj);
    let data_base = cached_base(b, instance_var, io, obj, slow);
    let off = offset as i32;
    let m = cranelift_codegen::ir::MemFlagsData::new();
    match TypeLayout::of_field(tag).repr {
        ScalarRepr::Bool | ScalarRepr::NullableBool => {
            b.ins().istore8(m, native, data_base, off);
            b.ins().jump(cont, &[]);
        }
        ScalarRepr::Char | ScalarRepr::NullableChar => {
            b.ins().istore32(m, native, data_base, off);
            b.ins().jump(cont, &[]);
        }
        ScalarRepr::I64 | ScalarRepr::U64 => {
            b.ins().store(m, native, data_base, off);
            b.ins().jump(cont, &[]);
        }
        ScalarRepr::F64 => {
            let f = if matches!(value, SlotKind::Float) {
                native
            } else {
                b.ins().fcvt_from_sint(types::F64, native)
            };
            b.ins().store(m, f, data_base, off);
            b.ins().jump(cont, &[]);
        }
        ScalarRepr::Narrow(width) => {
            emit::store_narrow(b, m, native, data_base, off, width);
            b.ins().jump(cont, &[]);
        }
        ScalarRepr::NullableNarrow(_) => {
            b.ins().store(m, native, data_base, off);
            b.ins().jump(cont, &[]);
        }
        ScalarRepr::NullableF32 => {
            let wide = if matches!(value, SlotKind::Float | SlotKind::F32) {
                native
            } else {
                b.ins().fcvt_from_sint(types::F64, native)
            };
            let narrow = b.ins().fdemote(types::F32, wide);
            let rounded = b.ins().fpromote(types::F64, narrow);
            b.ins().store(m, rounded, data_base, off);
            b.ins().jump(cont, &[]);
        }
        ScalarRepr::F32 => {
            let wide = if matches!(value, SlotKind::Float | SlotKind::F32) {
                native
            } else {
                b.ins().fcvt_from_sint(types::F64, native)
            };
            let narrow = b.ins().fdemote(types::F32, wide);
            b.ins().store(m, narrow, data_base, off);
            b.ins().jump(cont, &[]);
        }
        ScalarRepr::Variant => {
            b.ins().store(m, native, data_base, off);
            b.ins().jump(cont, &[]);
        }
        ScalarRepr::Ref | ScalarRepr::Boxed => {
            b.ins().jump(slow, &[]);
        }
    }

    b.switch_to_block(slow);
    let slot_v = b.ins().iconst(types::I64, slot as i64);
    let boxed = match value {
        SlotKind::Int => emit::box_int(b, native),
        SlotKind::U64 => emit::box_u64(b, native),
        SlotKind::Bool => emit::box_bool(b, native),
        SlotKind::Char => emit::box_char(b, native),
        SlotKind::Float => emit::box_f64(b, native),
        SlotKind::F32 => emit::box_f32(b, native),
        SlotKind::Variant => emit::box_variant(b, native),
        SlotKind::Str | SlotKind::Ref | SlotKind::Dynamic => {
            unreachable!("native field store only carries scalar values")
        }
    };
    let (vt, vp) = b.ins().isplit(boxed);
    call_checked_void(
        b,
        io,
        io.helpers.set_fixed_field,
        &[io.exec_ctx, obj_tag, obj_payload, slot_v, vt, vp],
    );
    b.ins().jump(cont, &[]);

    b.switch_to_block(cont);
}
pub(crate) fn store_compact(
    b: &mut FunctionBuilder,
    io: &FieldIo,
    instance_var: Option<Variable>,
    obj: Value,
    value: Value,
    offset: u32,
    tag: Option<vn_core::FieldKind>,
    slot: usize,
) {
    let slow = cold_block(b);
    let cont = b.create_block();
    let inline = b.create_block();

    let (obj_tag, obj_payload) = b.ins().isplit(obj);
    let (raw_value_tag, payload) = b.ins().isplit(value);
    let value_tag = b.ins().band_imm_u(raw_value_tag, emit::KIND_MASK);
    let kind = b.ins().band_imm_u(obj_tag, emit::KIND_MASK);
    let heap_ok = b.ins().icmp_imm_u(IntCC::Equal, kind, KIND_HEAP as i64);
    let heap = b.create_block();
    b.ins().brif(heap_ok, heap, &[], slow, &[]);
    b.switch_to_block(heap);
    let young = emit::is_young(b, obj_payload, &io.helpers.array_layout);
    b.ins().brif(young, inline, &[], slow, &[]);

    b.switch_to_block(inline);
    let data_base = cached_base(b, instance_var, io, obj, slow);
    let off = offset as i32;
    let m = cranelift_codegen::ir::MemFlagsData::new();
    match TypeLayout::of_field(tag).repr {
        ScalarRepr::Bool => {
            b.ins().istore8(m, payload, data_base, off);
        }
        ScalarRepr::NullableBool => {
            let raw = emit::unbox_niche(b, value_tag, payload, i64::from(COMPACT_BOOL_NULL));
            b.ins().istore8(m, raw, data_base, off);
        }
        ScalarRepr::Char => {
            b.ins().istore32(m, payload, data_base, off);
        }
        ScalarRepr::NullableChar => {
            let raw = emit::unbox_niche(b, value_tag, payload, i64::from(COMPACT_CHAR_NULL));
            b.ins().istore32(m, raw, data_base, off);
        }
        ScalarRepr::I64 | ScalarRepr::U64 => {
            b.ins().store(m, payload, data_base, off);
        }
        ScalarRepr::F64 => {
            let f = unbox_f64_coerce(b, value);
            b.ins().store(m, f, data_base, off);
        }
        ScalarRepr::F32 => {
            let wide = unbox_f64_coerce(b, value);
            let narrow = b.ins().fdemote(types::F32, wide);
            b.ins().store(m, narrow, data_base, off);
        }
        ScalarRepr::NullableF32 => {
            let is_null = b
                .ins()
                .icmp_imm_u(IntCC::Equal, value_tag, KIND_NULL as i64);
            let is_f32 = b.ins().icmp_imm_u(IntCC::Equal, value_tag, KIND_F32 as i64);
            let ok = b.ins().bor(is_null, is_f32);
            let store = b.create_block();
            b.ins().brif(ok, store, &[], slow, &[]);
            b.switch_to_block(store);
            let niche = b.ins().iconst(types::I64, COMPACT_F32_NULL as i64);
            let raw = b.ins().select(is_null, niche, payload);
            b.ins().store(m, raw, data_base, off);
        }
        ScalarRepr::Narrow(width) => {
            let is_int = b.ins().icmp_imm_u(IntCC::Equal, value_tag, KIND_INT as i64);
            let fits = emit::narrow_fits(b, payload, width);
            let ok = b.ins().band(is_int, fits);
            let store = b.create_block();
            b.ins().brif(ok, store, &[], slow, &[]);
            b.switch_to_block(store);
            emit::store_narrow(b, m, payload, data_base, off, width);
        }
        ScalarRepr::NullableNarrow(width) => {
            let is_null = b
                .ins()
                .icmp_imm_u(IntCC::Equal, value_tag, KIND_NULL as i64);
            let is_int = b.ins().icmp_imm_u(IntCC::Equal, value_tag, KIND_INT as i64);
            let fits = emit::narrow_fits(b, payload, width);
            let int_ok = b.ins().band(is_int, fits);
            let ok = b.ins().bor(is_null, int_ok);
            let store = b.create_block();
            b.ins().brif(ok, store, &[], slow, &[]);
            b.switch_to_block(store);
            let niche = b.ins().iconst(types::I64, COMPACT_NARROW_NULL);
            let raw = b.ins().select(is_null, niche, payload);
            b.ins().store(m, raw, data_base, off);
        }
        ScalarRepr::Variant => {
            let is_null = b
                .ins()
                .icmp_imm_u(IntCC::Equal, value_tag, KIND_NULL as i64);
            let is_variant = b
                .ins()
                .icmp_imm_u(IntCC::Equal, value_tag, KIND_ENUM as i64);
            let ok = b.ins().bor(is_null, is_variant);
            let store = b.create_block();
            b.ins().brif(ok, store, &[], slow, &[]);
            b.switch_to_block(store);
            let niche = b.ins().iconst(types::I64, COMPACT_VARIANT_NULL as i64);
            let raw = b.ins().select(is_null, niche, payload);
            b.ins().store(m, raw, data_base, off);
        }
        ScalarRepr::Ref => {
            let is_null = b
                .ins()
                .icmp_imm_u(IntCC::Equal, value_tag, KIND_NULL as i64);
            let null_niche = b.ins().iconst(types::I64, COMPACT_REF_NULL as i64);
            let stored = b.ins().select(is_null, null_niche, payload);
            b.ins().store(m, stored, data_base, off);
        }
        ScalarRepr::Boxed => {
            b.ins().store(m, value, data_base, off);
        }
    }
    b.ins().jump(cont, &[]);

    b.switch_to_block(slow);
    let slot_v = b.ins().iconst(types::I64, slot as i64);
    call_checked_void(
        b,
        io,
        io.helpers.set_fixed_field,
        &[
            io.exec_ctx,
            obj_tag,
            obj_payload,
            slot_v,
            raw_value_tag,
            payload,
        ],
    );
    b.ins().jump(cont, &[]);

    b.switch_to_block(cont);
}
