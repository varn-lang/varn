use super::*;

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
    let unset_block = b.create_block();
    b.ins()
        .brif(unset, unset_block, &[], done_block, &[value.into()]);

    b.switch_to_block(unset_block);
    let facts = b
        .ins()
        .ushr_imm_u(token_id, i64::from(vn_types::vm_value::TOKEN_ELEMENT_SHIFT));
    let settling = b.create_block();
    b.ins().brif(facts, settling, &[], write_block, &[]);

    b.switch_to_block(settling);
    let settled = is_already_settled(b, ctx, cell, cell_kind, facts);
    b.ins().brif(settled, write_block, &[], shared_block, &[]);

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

fn is_already_settled(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    cell: Value,
    cell_kind: Value,
    facts: Value,
) -> Value {
    use crate::clif::emit::array_disc;
    use cranelift_codegen::ir::{condcodes::IntCC, MemFlagsData};
    use vn_types::vm_value::{TOKEN_ELEMENT_SHIFT, TOKEN_STORAGE_SHIFT};
    let lay = &ctx.helpers.array_layout;
    let done = b.create_block();
    b.append_block_param(done, types::I8);
    let array = b.create_block();
    let is_array = b
        .ins()
        .icmp_imm_u(IntCC::Equal, cell_kind, lay.array_tag as i64);
    b.ins().brif(is_array, array, &[], done, &[is_array.into()]);

    b.switch_to_block(array);
    let payload = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        cell,
        lay.payload_off as i32,
    );
    let disc = array_disc(b, payload, lay);
    let wanted = b.ins().iadd_imm_u(disc, 1);
    let wanted = b
        .ins()
        .ishl_imm_u(wanted, i64::from(TOKEN_STORAGE_SHIFT - TOKEN_ELEMENT_SHIFT));
    let same = b.ins().icmp(IntCC::Equal, facts, wanted);
    b.ins().jump(done, &[same.into()]);

    b.switch_to_block(done);
    b.block_params(done)[0]
}
