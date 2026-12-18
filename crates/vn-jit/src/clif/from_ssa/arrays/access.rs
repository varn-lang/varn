use super::*;

pub(in super::super) fn emit_get(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    index: ValueId,
    dest: Option<ValueId>,
) -> Result<Out, String> {
    let exec_ctx = heap::exec_ctx(ctx);
    let want = dest.map_or(ArrayStorage::Boxed, |d| ctx.ssa.elem_storage(d));
    let key = load_value(b, ctx, values, index)?;

    let slow = cold_block(b);
    let merge = b.create_block();
    b.append_block_param(merge, want.clif_ty());

    let (data, len, disc) = view(b, ctx, values, object, slow)?;
    if !(ctx.elide.get() && ctx.fast_bounds.contains(&index)) {
        bounds(b, key, len, slow);
    }

    let matched = b.create_block();
    let other = b.create_block();
    let is_match = b
        .ins()
        .icmp_imm_u(IntCC::Equal, disc, i64::from(want.bits()));
    b.ins().brif(is_match, matched, &[], other, &[]);

    b.switch_to_block(matched);
    let off = b.ins().ishl_imm_u(key, want.scale());
    let addr = b.ins().iadd(data, off);
    let v = want.load(b, addr);
    b.ins().jump(merge, &[v.into()]);

    b.switch_to_block(other);
    if want == ArrayStorage::Boxed {
        let is_ref = b
            .ins()
            .icmp_imm_u(IntCC::Equal, disc, i64::from(ArrayStorage::Ref.bits()));
        let ref_arm = b.create_block();
        b.ins().brif(is_ref, ref_arm, &[], slow, &[]);
        b.switch_to_block(ref_arm);
        let off = b.ins().ishl_imm_u(key, ArrayStorage::Ref.scale());
        let addr = b.ins().iadd(data, off);
        let v = ArrayStorage::Ref.load(b, addr);
        b.ins().jump(merge, &[v.into()]);
    } else {
        unadopted_arm(b, want, disc, key, data, |b, wide, addr| {
            let v = wide.load(b, addr);
            b.ins().jump(merge, &[v.into()]);
        });
        let is_boxed = b.ins().icmp_imm_u(IntCC::Equal, disc, 0);
        let boxed_arm = b.create_block();
        b.ins().brif(is_boxed, boxed_arm, &[], slow, &[]);
        b.switch_to_block(boxed_arm);
        let off = b.ins().ishl_imm_u(key, 4);
        let addr = b.ins().iadd(data, off);
        let raw = b.ins().load(
            types::I128,
            cranelift_codegen::ir::MemFlagsData::trusted(),
            addr,
            0,
        );
        let v = want.unbox_elem(b, raw);
        b.ins().jump(merge, &[v.into()]);
    }

    b.switch_to_block(slow);
    let obj = heap::boxed_value(b, ctx, values, object)?;
    let (ot, op) = b.ins().isplit(obj);
    let boxed_key = box_int(b, key);
    let (kt, kp) = b.ins().isplit(boxed_key);
    crate::clif::from_ssa::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.jit_array_get_fast,
        &[exec_ctx, ot, op, kt, kp],
    )?;
    let r = crate::clif::emit::load_native_result(b, ctx.helpers, exec_ctx);
    let r = want.unbox_elem(b, r);

    super::super::store::drop_home_addrs(ctx);
    b.ins().jump(merge, &[r.into()]);

    b.switch_to_block(merge);
    let res = b.block_params(merge)[0];
    Ok(match want {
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
        | ArrayStorage::U64 => Out::Native(res),
        ArrayStorage::Ref => Out::Boxed(res),
        ArrayStorage::Boxed => Out::Boxed(res),
    })
}

pub(in super::super) fn emit_set(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    index: ValueId,
    value: ValueId,
) -> Result<(), String> {
    let exec_ctx = heap::exec_ctx(ctx);
    let src = ctx.ssa.elem_storage(value);
    let key = load_value(b, ctx, values, index)?;

    let slow = cold_block(b);
    let merge = b.create_block();

    if src.stores_without_barrier() {
        let raw = load_value(b, ctx, values, value)?;
        let (data, len, disc) = view(b, ctx, values, object, slow)?;
        if !(ctx.elide.get() && ctx.fast_bounds.contains(&index)) {
            bounds(b, key, len, slow);
        }

        let matched = b.create_block();
        let other = b.create_block();
        let is_match = b
            .ins()
            .icmp_imm_u(IntCC::Equal, disc, i64::from(src.bits()));
        b.ins().brif(is_match, matched, &[], other, &[]);

        b.switch_to_block(matched);
        let off = b.ins().ishl_imm_u(key, src.scale());
        let addr = b.ins().iadd(data, off);
        src.store(b, raw, addr);
        b.ins().jump(merge, &[]);

        b.switch_to_block(other);
        unadopted_arm(b, src, disc, key, data, |b, wide, addr| {
            wide.store(b, raw, addr);
            b.ins().jump(merge, &[]);
        });
        let is_boxed = b.ins().icmp_imm_u(IntCC::Equal, disc, 0);
        let boxed_arm = b.create_block();
        b.ins().brif(is_boxed, boxed_arm, &[], slow, &[]);
        b.switch_to_block(boxed_arm);
        let off = b.ins().ishl_imm_u(key, 4);
        let addr = b.ins().iadd(data, off);
        let boxed = src.box_elem(b, raw);
        b.ins().store(
            cranelift_codegen::ir::MemFlagsData::trusted(),
            boxed,
            addr,
            0,
        );
        b.ins().jump(merge, &[]);
    } else {
        b.ins().jump(slow, &[]);
    }

    b.switch_to_block(slow);
    let obj = heap::boxed_value(b, ctx, values, object)?;
    let (ot, op) = b.ins().isplit(obj);
    let boxed_key = box_int(b, key);
    let (kt, kp) = b.ins().isplit(boxed_key);
    let (vt, vp) = heap::boxed_parts(b, ctx, values, value)?;
    crate::clif::from_ssa::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.jit_array_set_fast,
        &[exec_ctx, ot, op, kt, kp, vt, vp],
    )?;

    ctx.views.clear(b);
    super::super::pinned::refill(b, ctx, values)?;

    super::super::store::drop_home_addrs(ctx);
    b.ins().jump(merge, &[]);

    b.switch_to_block(merge);
    Ok(())
}

pub(in super::super) fn emit_push(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    array: ValueId,
    value: ValueId,
) -> Result<bool, String> {
    let src = ctx.ssa.elem_storage(value);
    if !src.stores_without_barrier() {
        return Ok(false);
    }
    let exec_ctx = heap::exec_ctx(ctx);
    let raw = load_value(b, ctx, values, value)?;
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
    let data = b
        .ins()
        .load(types::I64, m, payload, lay.elems_ptr_off as i32);
    let off = b.ins().ishl_imm_u(len, src.scale());
    let addr = b.ins().iadd(data, off);
    src.store(b, raw, addr);
    let grown = b.ins().iadd_imm_s(len, 1);
    b.ins().store(m, grown, payload, lay.elems_len_off as i32);
    if let Some(view) = ctx.views.of(array) {
        b.def_var(view.len, grown);
    }
    b.ins().jump(merge, &[]);

    b.switch_to_block(slow);
    let (at, ap) = heap::boxed_parts(b, ctx, values, array)?;
    let (vt, vp) = heap::boxed_parts(b, ctx, values, value)?;
    crate::clif::from_ssa::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.array_push,
        &[exec_ctx, at, ap, vt, vp],
    )?;
    ctx.views.clear(b);
    super::super::pinned::refill(b, ctx, values)?;
    super::super::store::drop_home_addrs(ctx);
    b.ins().jump(merge, &[]);

    b.switch_to_block(merge);
    Ok(true)
}
