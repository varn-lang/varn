use super::super::Ctx;
use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_jit_image::JitHelpers;

pub(super) fn stage(b: &mut FunctionBuilder, ctx: &Ctx<'_>, vals: &[Value]) -> (Value, Value) {
    let addr = super::super::call::scratch_addr(b, ctx, vals.len().max(1));
    for (i, v) in vals.iter().enumerate() {
        b.ins().store(
            cranelift_codegen::ir::MemFlagsData::trusted(),
            *v,
            addr,
            (i * 16) as i32,
        );
    }
    (addr, b.ins().iconst(types::I64, vals.len() as i64))
}

pub(super) fn native(b: &mut FunctionBuilder, ectx: Value, h: &JitHelpers) -> Value {
    crate::clif::emit::load_native_result(b, h, ectx)
}
