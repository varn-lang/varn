use crate::clif::emit::{call_helper, call_helper_void, cold_block, load_native_result};
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::mir::{MirTy, RefShape};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::{generator_slot, ValueId};

use super::super::super::store::drop_home_addrs;
use super::super::super::{exceptions, Ctx};
use super::frames::call_with_frame;
use crate::clif::native_abi::{NativeShape, ShapeSignatures};

const SLOT_BYTES: i32 = std::mem::size_of::<vn_types::VmValue>() as i32;
const PAYLOAD_OFF: i32 = SLOT_BYTES / 2;

pub(crate) fn emit_generator_resume(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    object: ValueId,
    receiver: Value,
) -> Result<Value, String> {
    let (tag, cell) = b.ins().isplit(receiver);
    let merge = b.create_block();
    b.append_block_param(merge, types::I128);

    let is_a_cursor = matches!(
        ctx.mir.values[object.0 as usize].ty,
        MirTy::Ref {
            shape: RefShape::Generator,
            nullable: false,
        }
    );
    if is_a_cursor {
        let through = cold_block(b);
        let step = continue_suspended(b, ctx, cell, through)?;
        b.ins().jump(merge, &[step.into()]);
        b.switch_to_block(through);
    }
    let step = enter_through_helper(b, ctx, tag, cell)?;
    b.ins().jump(merge, &[step.into()]);

    b.switch_to_block(merge);
    drop_home_addrs(ctx);
    Ok(b.block_params(merge)[0])
}

fn continue_suspended(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    cell: Value,
    through: cranelift_codegen::ir::Block,
) -> Result<Value, String> {
    let m = MemFlagsData::trusted();
    let lay = &ctx.helpers.generator_layout;
    let calls = &ctx.helpers.call_layout;
    let ectx = ctx.exec_ctx;

    let control = b.ins().load(types::I64, m, cell, lay.cell_off as i32);
    let state = b.ins().iadd_imm_u(control, calls.rc_value_off as i64);
    let status = b.ins().uload8(types::I64, m, state, lay.status_off as i32);
    let suspended = b
        .ins()
        .icmp_imm_u(IntCC::Equal, status, lay.suspended as i64);
    let mounted = b.create_block();
    b.ins().brif(suspended, mounted, &[], through, &[]);

    b.switch_to_block(mounted);
    let closure = b.ins().load(types::I64, m, state, lay.closure_off as i32);
    let proto = b
        .ins()
        .load(types::I64, m, closure, calls.closure_proto_off as i32);
    let proto = b.ins().iadd_imm_u(proto, calls.rc_value_off as i64);
    let address = b
        .ins()
        .load(types::I64, m, proto, calls.proto_native_off as i32);
    let signature = b
        .ins()
        .load(types::I64, m, proto, calls.proto_native_sig_off as i32);
    let epoch = b
        .ins()
        .load(types::I64, m, proto, calls.proto_epoch_off as i32);
    let baked = crate::clif::reloc::abs_value(b, vn_jit_image::AbsSym::Epoch);
    let current = b.ins().icmp(IntCC::Equal, epoch, baked);
    let compiled = b.ins().icmp_imm_u(IntCC::NotEqual, address, 0);
    let ready = b.ins().band(current, compiled);
    let entered = b.create_block();
    b.ins().brif(ready, entered, &[], through, &[]);

    b.switch_to_block(entered);
    let in_progress = b.ins().iconst(types::I64, lay.in_progress as i64);
    b.ins()
        .istore8(m, in_progress, state, lay.status_off as i32);
    let outer = b.ins().load(types::I64, m, ectx, lay.running_off as i32);
    b.ins().store(m, outer, state, lay.outer_off as i32);
    b.ins().store(m, state, ectx, lay.running_off as i32);
    let slots = b.ins().load(types::I64, m, state, lay.slots_off as i32);
    let receiver = b.ins().load(
        types::I128,
        m,
        slots,
        i32::from(generator_slot::RECEIVER) * SLOT_BYTES,
    );

    let shape = NativeShape::new(&[], SlotKind::Dynamic);
    let sig_ref = b.import_signature(shape.signature());
    let returned = call_with_frame(b, ctx, ectx, closure, signature, |b| {
        let (tag, payload) = b.ins().isplit(receiver);
        exceptions::clear_error_flag(b, ctx)?;
        let call = b
            .ins()
            .call_indirect(sig_ref, address, &[ectx, closure, tag, payload]);
        Ok(b.inst_results(call).to_vec())
    })?;

    let next = b.ins().load(
        types::I64,
        m,
        slots,
        i32::from(generator_slot::NEXT) * SLOT_BYTES + PAYLOAD_OFF,
    );
    let yielded = b.ins().icmp_imm_u(IntCC::NotEqual, next, 0);
    let failed = b.ins().load(
        types::I64,
        m,
        ectx,
        ctx.helpers.jit_error_flag_offset as i32,
    );
    let fine = b.ins().icmp_imm_u(IntCC::Equal, failed, 0);
    let free = crate::clif::emit::is_past_the_barrier(b, cell, &ctx.helpers.array_layout);
    let plain = b.ins().band(yielded, fine);
    let plain = b.ins().band(plain, free);
    let paused = b.create_block();
    let settle = cold_block(b);
    let done = b.create_block();
    b.append_block_param(done, types::I128);
    b.ins().brif(plain, paused, &[], settle, &[]);

    b.switch_to_block(paused);
    let suspended = b.ins().iconst(types::I64, lay.suspended as i64);
    b.ins().istore8(m, suspended, state, lay.status_off as i32);
    b.ins().store(m, outer, ectx, lay.running_off as i32);
    let none = b.ins().iconst(types::I64, 0);
    b.ins().store(m, none, state, lay.outer_off as i32);
    let step = b.ins().iconcat(returned[0], returned[1]);
    b.ins().jump(done, &[step.into()]);

    b.switch_to_block(settle);
    call_helper_void(
        b,
        ctx.cc,
        ctx.helpers.generator_settle,
        &[ectx, returned[0], returned[1]],
    );
    exceptions::check_error_branch(b, ctx)?;
    let step = load_native_result(b, ctx.helpers, ectx);
    b.ins().jump(done, &[step.into()]);

    b.switch_to_block(done);
    Ok(b.block_params(done)[0])
}

fn enter_through_helper(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    tag: Value,
    cell: Value,
) -> Result<Value, String> {
    use super::super::direct::{call_entry, entry_out_slot};
    let out = entry_out_slot(b);
    let entry = call_helper(
        b,
        ctx.cc,
        ctx.helpers.generator_enter,
        &[ctx.exec_ctx, tag, cell, out],
    );
    let entered = b.create_block();
    let done = b.create_block();
    let taken = b.ins().icmp_imm_u(IntCC::NotEqual, entry, 0);
    b.ins().brif(taken, entered, &[], done, &[]);
    b.switch_to_block(entered);
    let (returned, _) = call_entry(b, ctx, entry, out)?;
    let (tag, payload) = b.ins().isplit(returned);
    call_helper_void(
        b,
        ctx.cc,
        ctx.helpers.generator_leave,
        &[ctx.exec_ctx, tag, payload],
    );
    b.ins().jump(done, &[]);
    b.switch_to_block(done);
    exceptions::check_error_branch(b, ctx)?;
    Ok(load_native_result(b, ctx.helpers, ctx.exec_ctx))
}
