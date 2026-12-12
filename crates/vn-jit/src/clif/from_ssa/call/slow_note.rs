use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{types, Block, BlockArg, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_jit_image::SlowCall;

use super::super::super::emit::call_helper;
use super::super::Ctx;

pub(crate) fn noted_block(b: &mut FunctionBuilder) -> Block {
    let block = cold_block(b);
    b.append_block_param(block, types::I64);
    block
}

pub(crate) fn because(b: &mut FunctionBuilder, reason: SlowCall) -> BlockArg {
    code(b, reason).into()
}

pub(crate) fn code(b: &mut FunctionBuilder, reason: SlowCall) -> Value {
    b.ins().iconst(types::I64, reason as i64)
}

pub(crate) fn enter_noted(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    block: Block,
) -> Result<(), String> {
    b.switch_to_block(block);
    let reason = b.block_params(block)[0];
    note(b, ctx, reason)
}

pub(crate) fn note(b: &mut FunctionBuilder, ctx: &Ctx<'_>, reason: Value) -> Result<(), String> {
    let none = b.ins().iconst(types::I64, 0);
    note_callee(b, ctx, reason, none, none)
}

pub(crate) fn note_callee(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    reason: Value,
    proto: Value,
    expected: Value,
) -> Result<(), String> {
    let ectx = ctx.frame_for("slow call")?.exec_ctx;
    call_helper(
        b,
        ctx.cc,
        ctx.helpers.jit_note_slow_call,
        &[ectx, reason, proto, expected],
    );
    Ok(())
}
