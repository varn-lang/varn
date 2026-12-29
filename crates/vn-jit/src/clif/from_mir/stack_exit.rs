use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::emit::{call_from_site, call_helper_void};
use super::context::{Ctx, SelfAbi};
use vn_jit_image::JitHelpers;

pub(super) fn guard_headroom(b: &mut FunctionBuilder, ctx: &Ctx<'_>) {
    let helpers = ctx.helpers;
    let m = MemFlagsData::trusted();
    let sp = b.ins().get_stack_pointer(types::I64);
    let floor = b.ins().load(
        types::I64,
        m,
        ctx.exec_ctx,
        helpers.jit_stack_floor_offset as i32,
    );
    let exhausted = b.ins().icmp(IntCC::UnsignedLessThan, sp, floor);
    guard_limit(b, ctx, exhausted, helpers.stack_overflow);
}

fn guard_limit(b: &mut FunctionBuilder, ctx: &Ctx<'_>, exhausted: Value, helper: usize) {
    let raise = cold_block(b);
    let cont = b.create_block();
    b.ins().brif(exhausted, raise, &[], cont, &[]);

    b.switch_to_block(raise);
    raise_overflow(b, ctx, helper);

    b.switch_to_block(cont);
}

fn raise_overflow(b: &mut FunctionBuilder, ctx: &Ctx<'_>, helper: usize) {
    let helpers = ctx.helpers;
    let m = MemFlagsData::trusted();
    let site = super::exceptions::site(ctx);
    let zero = b.ins().iconst(types::I64, 0);
    let err_off = helpers.jit_error_flag_offset as i32;
    b.ins().store(m, zero, ctx.exec_ctx, err_off);
    let given = [zero; 4];
    call_from_site(b, ctx.cc, ctx.exec_ctx, site.as_ref(), helper, &given);
    let (landing, err_ret) = ctx.exits(b);
    match (landing, err_ret) {
        (Some(handler), _) => {
            let thrown = b.ins().load(
                types::I128,
                m,
                ctx.exec_ctx,
                helpers.jit_native_result_offset as i32,
            );
            b.declare_value_needs_stack_map(thrown);
            b.ins().store(m, zero, ctx.exec_ctx, err_off);
            b.ins().jump(handler, &[thrown.into()]);
        }
        (None, Some(error_return)) => {
            b.ins().jump(error_return, &[]);
        }
        (None, None) => super::exceptions::emit_placeholder_return(b, ctx),
    }
}

pub(super) fn guard_self_call(b: &mut FunctionBuilder, ctx: &Ctx<'_>, abi: &SelfAbi) -> Value {
    let helpers = ctx.helpers;
    let sp = b.ins().get_stack_pointer(types::I64);
    let floor = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        ctx.exec_ctx,
        helpers.jit_stack_floor_offset as i32,
    );
    let stack_low = b.ins().icmp(IntCC::UnsignedLessThan, sp, floor);
    let too_deep = b.ins().icmp_imm_u(
        IntCC::UnsignedGreaterThanOrEqual,
        abi.depth,
        helpers.call_layout.max_call_depth as i64,
    );
    let raise_stack = cold_block(b);
    let raise_depth = cold_block(b);
    let check_depth = b.create_block();
    let cont = b.create_block();
    b.ins().brif(stack_low, raise_stack, &[], check_depth, &[]);

    b.switch_to_block(check_depth);
    b.ins().brif(too_deep, raise_depth, &[], cont, &[]);

    b.switch_to_block(raise_stack);
    raise_overflow(b, ctx, helpers.stack_overflow);
    b.switch_to_block(raise_depth);
    raise_overflow(b, ctx, helpers.call_depth_overflow);

    b.switch_to_block(cont);
    b.ins().iadd_imm_u(abi.depth, 1)
}

pub(super) fn stop_if_self_call_failed(b: &mut FunctionBuilder, ctx: &Ctx<'_>, abi: &SelfAbi) {
    let flag = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        ctx.exec_ctx,
        ctx.helpers.jit_error_flag_offset as i32,
    );
    let failed = cold_block(b);
    let cont = b.create_block();
    b.ins().brif(flag, failed, &[], cont, &[]);

    b.switch_to_block(failed);
    let ip = b.ins().iconst(types::I64, i64::from(ctx.site_ip.get()));
    let given = [ctx.exec_ctx, abi.depth, ip];
    call_helper_void(b, ctx.cc, ctx.helpers.jit_unwind_self, &given);
    let (_, leave) = ctx.exits(b);
    b.ins()
        .jump(leave.expect("a body without handlers returns"), &[]);

    b.switch_to_block(cont);
}

pub(super) fn poll(b: &mut FunctionBuilder, ctx: &Ctx<'_>) {
    super::super::alloc::emit_gc_poll(b, ctx.helpers, ctx.exec_ctx, |b| {
        if ctx.frame.is_some() {
            return collect(b, ctx);
        }
        let m = MemFlagsData::trusted();
        let off = ctx.helpers.jit_exit_offset as i32;
        let caller = b.ins().load(types::I128, m, ctx.exec_ctx, off);
        publish(b, ctx.helpers, ctx.exec_ctx);
        collect(b, ctx);
        b.ins().store(m, caller, ctx.exec_ctx, off);
    });
}

fn collect(b: &mut FunctionBuilder, ctx: &Ctx<'_>) {
    call_helper_void(b, ctx.cc, ctx.helpers.gc_safepoint, &[ctx.exec_ctx]);
}

pub(crate) fn publish(b: &mut FunctionBuilder, helpers: &JitHelpers, exec_ctx: Value) {
    let sp = b.ins().get_stack_pointer(types::I64);
    let fp = b.ins().get_frame_pointer(types::I64);
    let off = helpers.jit_exit_offset as i32;
    b.ins().store(MemFlagsData::trusted(), sp, exec_ctx, off);
    b.ins()
        .store(MemFlagsData::trusted(), fp, exec_ctx, off + 8);
}
