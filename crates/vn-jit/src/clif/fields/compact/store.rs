use super::*;

pub(super) fn call_checked_void(
    b: &mut FunctionBuilder,
    io: &FieldIo,
    helper: usize,
    args: &[Value],
) {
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
