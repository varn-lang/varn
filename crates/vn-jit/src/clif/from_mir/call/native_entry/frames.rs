use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::super::emit::call_helper_void;
use super::super::super::store::drop_home_addrs;
use super::super::super::{stack_exit, Ctx};
use super::marshal::{box_call_result, stage_argv};
use crate::clif::native_abi::{NativeShape, ShapeSignatures};
use vn_jit_image::NATIVE_FRAMELESS;
use vn_types::mir::CallRest;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;

fn emit_pop_for(b: &mut FunctionBuilder, ctx: &Ctx<'_>, ectx: Value, frameless: Value) {
    let pop = b.create_block();
    let after = b.create_block();
    b.ins().brif(frameless, after, &[], pop, &[]);

    b.switch_to_block(pop);
    leave_frame(b, ctx, ectx);
    b.ins().jump(after, &[]);

    b.switch_to_block(after);
}

fn enter_frame(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    ectx: Value,
    closure: Value,
) -> Result<(), String> {
    stack_exit::guard_headroom(b, ctx);
    push_frame(b, ctx, ectx, closure)
}

fn enter_unless_frameless(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    ectx: Value,
    closure: Value,
    signature: Value,
) -> Result<Value, String> {
    let bit = b.ins().band_imm_u(signature, NATIVE_FRAMELESS as i64);
    let frameless = b.ins().icmp_imm_u(IntCC::NotEqual, bit, 0);
    let push = b.create_block();
    let invoke = b.create_block();
    b.ins().brif(frameless, invoke, &[], push, &[]);

    b.switch_to_block(push);
    enter_frame(b, ctx, ectx, closure)?;
    b.ins().jump(invoke, &[]);

    b.switch_to_block(invoke);
    Ok(frameless)
}

pub(super) fn call_with_frame(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    ectx: Value,
    closure: Value,
    signature: Value,
    call: impl FnOnce(&mut FunctionBuilder) -> Result<Vec<Value>, String>,
) -> Result<Vec<Value>, String> {
    let frameless = enter_unless_frameless(b, ctx, ectx, closure, signature)?;
    let results = call(b)?;
    emit_pop_for(b, ctx, ectx, frameless);
    Ok(results)
}

fn leave_frame(b: &mut FunctionBuilder, ctx: &Ctx<'_>, ectx: Value) {
    pop_frame(b, ctx, ectx);
    stack_exit::publish(b, ctx.helpers, ectx);
}

#[derive(Clone, Copy)]
pub(super) enum Entry {
    At { address: Value, signature: Value },
    Itself,
}

pub(super) struct Compiled<'a> {
    pub entry: Entry,
    pub closure: Value,
    pub receiver: Value,
    pub args: &'a [ValueId],
    pub shape: &'a NativeShape,
    pub rest: Option<CallRest>,
}

pub(super) fn enter_compiled(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    target: &Compiled<'_>,
    dest_kind: SlotKind,
) -> Result<Value, String> {
    let ectx = ctx.frame_for("compiled call")?.exec_ctx;
    let frameless = match target.entry {
        Entry::At { signature, .. } => Some(enter_unless_frameless(
            b,
            ctx,
            ectx,
            target.closure,
            signature,
        )?),
        Entry::Itself => {
            enter_frame(b, ctx, ectx, target.closure)?;
            None
        }
    };
    let argv = stage_argv(
        b,
        ctx,
        values,
        ectx,
        target.closure,
        target.receiver,
        target.args,
        target.shape,
        target.rest,
    )?;
    crate::clif::from_mir::exceptions::clear_error_flag(b, ctx)?;
    let inst = match target.entry {
        Entry::At { address, .. } => {
            let sig_ref = b.import_signature(target.shape.signature());
            b.ins().call_indirect(sig_ref, address, &argv)
        }
        Entry::Itself => b.ins().call(ctx.self_ref, &argv),
    };
    let res = b.inst_results(inst).to_vec();
    match frameless {
        Some(frameless) => emit_pop_for(b, ctx, ectx, frameless),
        None => leave_frame(b, ctx, ectx),
    }
    crate::clif::from_mir::exceptions::check_error_branch(b, ctx)?;
    let result = box_call_result(
        b,
        ctx,
        &res,
        crate::clif::native_abi::NativeClass::of(target.shape.ret),
        dest_kind,
    )?;
    drop_home_addrs(ctx);
    Ok(result)
}

fn push_frame(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    ectx: Value,
    closure: Value,
) -> Result<(), String> {
    let lay = &ctx.helpers.call_layout;
    let m = MemFlagsData::trusted();
    let len = b.ins().load(types::I64, m, ectx, lay.frames_len_off as i32);
    let cap = b.ins().load(types::I64, m, ectx, lay.frames_cap_off as i32);
    let full = b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, len, cap);
    let deep = b.ins().icmp_imm_u(
        IntCC::UnsignedGreaterThanOrEqual,
        len,
        lay.max_call_depth as i64,
    );
    let out_of_line = b.ins().bor(full, deep);
    let inline = b.create_block();
    let grow = cold_block(b);
    let done = b.create_block();
    b.ins().brif(out_of_line, grow, &[], inline, &[]);

    b.switch_to_block(grow);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.jit_push_native_frame,
        &[ectx, closure],
    )?;
    b.ins().jump(done, &[]);

    b.switch_to_block(inline);
    let base = b.ins().load(types::I64, m, ectx, lay.frames_ptr_off as i32);
    let off = b.ins().imul_imm_u(len, lay.frame_size as i64);
    let slot = b.ins().iadd(base, off);
    let caller = b.ins().iadd_imm_s(slot, -(lay.frame_size as i64));
    let pending = b
        .ins()
        .load(types::I64, m, ectx, ctx.helpers.jit_site_ip_offset as i32);
    let known = b.ins().load(types::I64, m, caller, lay.frame_ip_off as i32);
    let noted = b.ins().icmp_imm_u(IntCC::NotEqual, pending, 0);
    let settled = b.ins().select(noted, pending, known);
    b.ins().store(m, settled, caller, lay.frame_ip_off as i32);
    let none = b.ins().iconst(types::I64, 0);
    b.ins()
        .store(m, none, ectx, ctx.helpers.jit_site_ip_offset as i32);
    let control = b.ins().iadd_imm_s(closure, -(lay.rc_value_off as i64));
    let strong = b
        .ins()
        .load(types::I64, m, control, lay.rc_strong_off as i32);
    let strong = b.ins().iadd_imm_u(strong, 1);
    b.ins().store(m, strong, control, lay.rc_strong_off as i32);
    b.ins()
        .store(m, control, slot, lay.frame_closure_off as i32);
    let zero = b.ins().iconst(types::I64, 0);
    b.ins().store(m, zero, slot, lay.frame_ip_off as i32);
    b.ins().store(m, zero, slot, lay.frame_class_off as i32);
    let no_activation = b.ins().iconst(types::I64, lay.no_activation as i64);
    b.ins()
        .store(m, no_activation, slot, lay.frame_base_off as i32);
    let no_return = b.ins().iconst(types::I64, lay.no_return_reg as i64);
    b.ins()
        .istore16(m, no_return, slot, lay.frame_return_reg_off as i32);
    b.ins().istore8(m, zero, slot, lay.frame_awaited_off as i32);
    let len = b.ins().iadd_imm_u(len, 1);
    b.ins().store(m, len, ectx, lay.frames_len_off as i32);
    b.ins().jump(done, &[]);

    b.switch_to_block(done);
    Ok(())
}

fn pop_frame(b: &mut FunctionBuilder, ctx: &Ctx<'_>, ectx: Value) {
    let lay = &ctx.helpers.call_layout;
    let m = MemFlagsData::trusted();
    let none = b.ins().iconst(types::I64, 0);
    b.ins()
        .store(m, none, ectx, ctx.helpers.jit_site_ip_offset as i32);
    let len = b.ins().load(types::I64, m, ectx, lay.frames_len_off as i32);
    let len = b.ins().iadd_imm_s(len, -1);
    b.ins().store(m, len, ectx, lay.frames_len_off as i32);
    let base = b.ins().load(types::I64, m, ectx, lay.frames_ptr_off as i32);
    let off = b.ins().imul_imm_u(len, lay.frame_size as i64);
    let slot = b.ins().iadd(base, off);
    let control = b
        .ins()
        .load(types::I64, m, slot, lay.frame_closure_off as i32);
    let closure = b.ins().iadd_imm_s(control, lay.rc_value_off as i64);
    let strong = b
        .ins()
        .load(types::I64, m, control, lay.rc_strong_off as i32);
    let last = b.ins().icmp_imm_u(IntCC::Equal, strong, 1);
    let release = cold_block(b);
    let keep = b.create_block();
    let done = b.create_block();
    b.ins().brif(last, release, &[], keep, &[]);

    b.switch_to_block(release);
    call_helper_void(b, ctx.cc, ctx.helpers.jit_release_closure, &[closure]);
    b.ins().jump(done, &[]);

    b.switch_to_block(keep);
    let strong = b.ins().iadd_imm_s(strong, -1);
    b.ins().store(m, strong, control, lay.rc_strong_off as i32);
    b.ins().jump(done, &[]);

    b.switch_to_block(done);
}
