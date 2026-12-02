use super::super::super::super::emit;
use cranelift_codegen::ir::Value;
use cranelift_frontend::FunctionBuilder;

pub(in crate::clif::from_ssa) fn emit_is_str(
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
