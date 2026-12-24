use super::*;

pub(super) fn emit_char_code_at(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    recv_tag: Value,
    recv_payload: Value,
    pos_tag: Value,
    pos_payload: Value,
) -> Result<Value, String> {
    use cranelift_codegen::ir::{condcodes::IntCC, MemFlagsData};
    let m = MemFlagsData::trusted();
    let frame = ctx.frame_for("charCodeAt")?;
    let zero = b.ins().iconst(types::I64, 0);

    let merge = b.create_block();
    b.append_block_param(merge, types::I64);
    let slow = cold_block(b);

    let answer = |b: &mut FunctionBuilder, v: Value| {
        b.ins().jump(merge, &[v.into()]);
    };

    let kind_of = |b: &mut FunctionBuilder, tag: Value| {
        b.ins()
            .band_imm_u(tag, vn_types::vm_value::KIND_MASK as i64)
    };
    let pos_kind = kind_of(b, pos_tag);
    let pos_is_int =
        b.ins()
            .icmp_imm_u(IntCC::Equal, pos_kind, vn_types::vm_value::KIND_INT as i64);
    let int_path = b.create_block();
    b.ins().brif(pos_is_int, int_path, &[], slow, &[]);

    b.switch_to_block(int_path);
    let negative = b.ins().icmp(IntCC::SignedLessThan, pos_payload, zero);
    let nonneg = b.create_block();
    b.ins().brif(negative, slow, &[], nonneg, &[]);

    b.switch_to_block(nonneg);
    let recv_kind = kind_of(b, recv_tag);
    let is_sso = b
        .ins()
        .icmp_imm_u(IntCC::Equal, recv_kind, vn_types::vm_value::KIND_SSO as i64);
    let sso_path = b.create_block();
    let heap_path = b.create_block();
    b.ins().brif(is_sso, sso_path, &[], heap_path, &[]);

    b.switch_to_block(sso_path);
    let shifted = b.ins().ushr_imm_u(recv_tag, 8);
    let sso_len = b.ins().band_imm_u(shifted, 0xFF);
    let past_end = b
        .ins()
        .icmp(IntCC::UnsignedGreaterThanOrEqual, pos_payload, sso_len);
    let sso_in_range = b.create_block();
    b.ins().brif(past_end, slow, &[], sso_in_range, &[]);

    b.switch_to_block(sso_in_range);
    let upper_text = b
        .ins()
        .ushr_imm_u(recv_tag, i64::from(vn_types::vm_value::SSO_TEXT_SHIFT));
    let any_text = b.ins().bor(recv_payload, upper_text);
    let high = b
        .ins()
        .band_imm_u(any_text, vn_types::vm_value::SSO_HIGH_BITS as i64);
    let non_ascii = b.ins().icmp_imm_u(IntCC::NotEqual, high, 0);
    let sso_ascii = b.create_block();
    b.ins().brif(non_ascii, slow, &[], sso_ascii, &[]);

    b.switch_to_block(sso_ascii);
    let three = b.ins().iconst(types::I64, 3);
    let bit = b.ins().ishl(pos_payload, three);
    let in_payload = b.ins().icmp_imm_u(IntCC::UnsignedLessThan, pos_payload, 8);
    let word = b.ins().select(in_payload, recv_payload, upper_text);
    let moved = b.ins().ushr(word, bit);
    let byte = b.ins().band_imm_u(moved, 0xFF);
    answer(b, byte);

    b.switch_to_block(heap_path);
    let lay = &ctx.helpers.array_layout;
    let str_layout = &ctx.helpers.str_layout;
    let cell_kind = b
        .ins()
        .uload8(types::I64, m, recv_payload, lay.kind_off as i32);
    let is_str = b
        .ins()
        .icmp_imm_u(IntCC::Equal, cell_kind, lay.str_tag as i64);
    let str_cell = b.create_block();
    b.ins().brif(is_str, str_cell, &[], slow, &[]);

    b.switch_to_block(str_cell);
    let cell_base = b.ins().iadd_imm_u(recv_payload, lay.payload_off as i64);
    let disc = b.ins().uload8(types::I64, m, cell_base, 0);
    let is_shared = b
        .ins()
        .icmp_imm_u(IntCC::Equal, disc, str_layout.shared_disc as i64);
    let shared_cell = b.create_block();
    b.ins().brif(is_shared, shared_cell, &[], slow, &[]);

    b.switch_to_block(shared_cell);
    let ascii = b
        .ins()
        .uload8(types::I64, m, cell_base, str_layout.shared_ascii_off as i32);
    let is_ascii = b
        .ins()
        .icmp_imm_u(IntCC::Equal, ascii, str_layout.ascii_yes as i64);
    let ascii_cell = b.create_block();
    b.ins().brif(is_ascii, ascii_cell, &[], slow, &[]);

    b.switch_to_block(ascii_cell);
    let arc_ptr = b
        .ins()
        .load(types::I64, m, cell_base, str_layout.shared_arc_off as i32);
    let arc_len = b.ins().load(
        types::I64,
        m,
        cell_base,
        (str_layout.shared_arc_off + 8) as i32,
    );
    let past_heap_end = b
        .ins()
        .icmp(IntCC::UnsignedGreaterThanOrEqual, pos_payload, arc_len);
    let heap_in_range = b.create_block();
    b.ins().brif(past_heap_end, slow, &[], heap_in_range, &[]);

    b.switch_to_block(heap_in_range);
    let data = b.ins().iadd_imm_u(arc_ptr, str_layout.arc_data_off as i64);
    let at = b.ins().iadd(data, pos_payload);
    let heap_byte = b.ins().uload8(types::I64, m, at, 0);
    answer(b, heap_byte);

    b.switch_to_block(slow);
    let code = crate::clif::from_mir::exceptions::call_checked_value(
        b,
        ctx,
        ctx.helpers.str_char_code_at,
        &[frame.exec_ctx, recv_tag, recv_payload, pos_tag, pos_payload],
    )?;
    b.ins().jump(merge, &[code.into()]);

    b.switch_to_block(merge);
    Ok(box_int(b, b.block_params(merge)[0]))
}

pub(super) fn emit_generator_resume(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    receiver: Value,
) -> Result<Value, String> {
    let exec_ctx = ctx.exec_ctx;
    let (gen_tag, gen_payload) = b.ins().isplit(receiver);
    let out = super::super::direct::entry_out_slot(b);
    let entry = super::super::super::super::emit::call_helper(
        b,
        ctx.cc,
        ctx.helpers.generator_enter,
        &[exec_ctx, gen_tag, gen_payload, out],
    );
    let entered = b.create_block();
    let merge = b.create_block();
    let taken = b
        .ins()
        .icmp_imm_u(cranelift_codegen::ir::condcodes::IntCC::NotEqual, entry, 0);
    b.ins().brif(taken, entered, &[], merge, &[]);
    b.switch_to_block(entered);
    let (returned, _) = super::super::direct::call_entry(b, ctx, entry, out)?;
    let (tag, payload) = b.ins().isplit(returned);
    super::super::super::super::emit::call_helper_void(
        b,
        ctx.cc,
        ctx.helpers.generator_leave,
        &[exec_ctx, tag, payload],
    );
    b.ins().jump(merge, &[]);
    b.switch_to_block(merge);
    super::super::super::store::drop_home_addrs(ctx);
    crate::clif::from_mir::exceptions::check_error_branch(b, ctx)?;
    Ok(crate::clif::emit::load_native_result(
        b,
        ctx.helpers,
        exec_ctx,
    ))
}

pub(super) fn emit_stamp(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    value: Value,
    token: (Value, Value),
) -> Result<Value, String> {
    use cranelift_codegen::ir::condcodes::IntCC;
    use cranelift_codegen::ir::MemFlagsData;
    let trusted = MemFlagsData::trusted();
    let (token_tag, token_id) = token;
    let (tag, cell) = b.ins().isplit(value);
    let kind = b
        .ins()
        .band_imm_u(tag, vn_types::vm_value::KIND_MASK as i64);
    let scalar_block = b.create_block();
    let other_block = b.create_block();
    let owned_block = b.create_block();
    let write_block = b.create_block();
    let shared_block = b.create_block();
    let done_block = b.create_block();
    b.append_block_param(done_block, types::I128);

    let carries_mask = b.ins().iconst(types::I64, STAMPABLE_KINDS as i64);
    let kind_bit = b.ins().ushr(carries_mask, kind);
    let carries = b.ins().band_imm_u(kind_bit, 1);
    b.ins().brif(carries, scalar_block, &[], other_block, &[]);

    b.switch_to_block(scalar_block);
    let wide_id = b
        .ins()
        .ishl_imm_u(token_id, i64::from(vn_types::vm_value::TYPE_SHIFT));
    let typed_tag = b.ins().bor(kind, wide_id);
    let stamped = b.ins().iconcat(typed_tag, cell);
    b.ins().jump(done_block, &[stamped.into()]);

    b.switch_to_block(other_block);
    let is_heap = b
        .ins()
        .icmp_imm_u(IntCC::Equal, kind, vn_types::vm_value::KIND_HEAP as i64);
    let heap_block = b.create_block();
    let bare_block = b.create_block();
    b.ins().brif(is_heap, heap_block, &[], bare_block, &[]);

    b.switch_to_block(bare_block);
    let is_short_text = b
        .ins()
        .icmp_imm_u(IntCC::Equal, kind, vn_types::vm_value::KIND_SSO as i64);
    b.ins().brif(
        is_short_text,
        shared_block,
        &[],
        done_block,
        &[value.into()],
    );

    b.switch_to_block(heap_block);
    let cell_kind = b.ins().uload8(
        types::I64,
        trusted,
        cell,
        vn_types::cell::HEADER_KIND_OFF as i32,
    );
    let is_text = b.ins().icmp_imm_u(
        IntCC::Equal,
        cell_kind,
        ctx.helpers.array_layout.str_tag as i64,
    );
    let is_variant = b.ins().icmp_imm_u(
        IntCC::Equal,
        cell_kind,
        vn_types::cell::CELL_KIND_VARIANT as i64,
    );
    let other_cell = b.create_block();
    let variant_block = b.create_block();
    b.ins().brif(is_text, shared_block, &[], other_cell, &[]);

    b.switch_to_block(other_cell);
    b.ins()
        .brif(is_variant, variant_block, &[], owned_block, &[]);

    b.switch_to_block(variant_block);
    let slots = b.ins().load(
        types::I32,
        trusted,
        cell,
        (vn_types::cell::HEADER_BYTES + vn_types::value::VARIANT_LEN_OFF) as i32,
    );
    b.ins().brif(slots, owned_block, &[], shared_block, &[]);

    b.switch_to_block(owned_block);
    let held = b.ins().load(
        types::I32,
        trusted,
        cell,
        vn_types::cell::HEADER_TYPE_OFF as i32,
    );
    let unset = b.ins().iadd_imm_u(held, 1);
    let unset = b.ins().icmp_imm_u(IntCC::UnsignedLessThanOrEqual, unset, 1);
    b.ins()
        .brif(unset, write_block, &[], done_block, &[value.into()]);

    b.switch_to_block(write_block);
    let id = b.ins().ireduce(types::I32, token_id);
    b.ins()
        .store(trusted, id, cell, vn_types::cell::HEADER_TYPE_OFF as i32);
    b.ins().jump(done_block, &[value.into()]);

    b.switch_to_block(shared_block);
    let ectx = ctx.frame_for("stamp")?.exec_ctx;
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.stamp,
        &[ectx, tag, cell, token_tag, token_id],
    )?;
    let apart = crate::clif::emit::load_native_result(b, ctx.helpers, ectx);
    b.ins().jump(done_block, &[apart.into()]);

    b.switch_to_block(done_block);
    Ok(b.block_params(done_block)[0])
}
