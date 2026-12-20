use super::super::super::super::emit::{self, box_bool, box_found_index};
use super::super::super::exceptions::call_checked_value;
use super::super::super::Ctx;
use cranelift_codegen::ir::Value;
use cranelift_frontend::FunctionBuilder;
use vn_core::intrinsic_ops::StrProbe;

pub(in crate::clif::from_mir) fn emit_is_str(
    b: &mut FunctionBuilder,
    alay: &vn_jit_image::JitArrayLayout,
    tag: Value,
    payload: Value,
    yes: cranelift_codegen::ir::Block,
    no: cranelift_codegen::ir::Block,
) {
    use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder};
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let k = b.ins().band_imm_u(tag, emit::KIND_MASK);
    let is_sso = b
        .ins()
        .icmp_imm_u(IntCC::Equal, k, vn_types::vm_value::KIND_SSO as i64);
    let is_heap = b.ins().icmp_imm_u(IntCC::Equal, k, emit::HEAP_KIND);
    let walk = b.create_block();
    let not_sso = b.create_block();
    b.ins().brif(is_sso, yes, &[], not_sso, &[]);
    b.switch_to_block(not_sso);
    b.ins().brif(is_heap, walk, &[], no, &[]);
    b.switch_to_block(walk);
    let tagb = b.ins().uload8(types::I64, m, payload, alay.kind_off as i32);
    let is_str = b.ins().icmp_imm_u(IntCC::Equal, tagb, alay.str_tag as i64);
    b.ins().brif(is_str, yes, &[], no, &[]);
}

pub(crate) fn str_probe(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    probe: StrProbe,
    receiver: (Value, Value),
    argument: (Value, Value),
) -> Result<Value, String> {
    let helper = match probe {
        StrProbe::StartsWith => ctx.helpers.str_starts_with,
        StrProbe::EndsWith => ctx.helpers.str_ends_with,
        StrProbe::Includes => ctx.helpers.str_includes,
        StrProbe::IndexOf => ctx.helpers.str_index_of,
    };
    let ectx = ctx.frame_for("string probe")?.exec_ctx;
    let found = call_checked_value(
        b,
        ctx,
        helper,
        &[ectx, receiver.0, receiver.1, argument.0, argument.1],
    )?;
    Ok(match probe {
        StrProbe::IndexOf => box_found_index(b, found),
        StrProbe::StartsWith | StrProbe::EndsWith | StrProbe::Includes => box_bool(b, found),
    })
}
