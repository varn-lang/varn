use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::super::emit::call_helper;
use super::super::super::{heap, store, Ctx};
use super::super::direct::{entry_out_slot, run_entered_or};
use super::super::invoke::boxed_window;
use super::super::native_entry::{self, NativeCall};
use super::super::slow_note::{code, enter_noted, note, noted_block};
use super::cache::{boxed_landing, instance_class, probe_ways, vtable_method, Site};
use vn_jit_image::SlowCall;
use vn_types::ssa::ValueId;

#[derive(Clone, Copy)]
pub(crate) enum InvokeTarget {
    Slot(u16),
    Selector(u32),
}

pub(crate) fn emit_invoke_slot(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    recv: ValueId,
    target: InvokeTarget,
    args: &[ValueId],
    cs: u16,
    dest: Option<ValueId>,
) -> Result<Value, String> {
    use cranelift_codegen::ir::condcodes::IntCC;
    use cranelift_codegen::ir::types;
    let frame = ctx.frame_for("invoke slot")?;
    let receiver = heap::boxed_value(b, ctx, values, recv)?;
    let window = boxed_window(b, ctx, values, receiver, args)?;
    let key_v = b.ins().iconst(
        types::I64,
        match target {
            InvokeTarget::Slot(slot) => i64::from(slot),
            InvokeTarget::Selector(selector) => i64::from(selector),
        },
    );
    let cs_v = b.ins().iconst(types::I64, i64::from(cs));
    let total = b.ins().iconst(types::I64, (args.len() + 1) as i64);

    let slow = noted_block(b);
    let merge = b.create_block();
    b.append_block_param(merge, types::I128);
    let out = entry_out_slot(b);

    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let ectx = frame.exec_ctx;

    let (rt, rp) = b.ins().isplit(receiver);
    let class_id = instance_class(b, ctx, (rt, rp), cs, slow);
    let site = Site {
        closure: frame.closure,
        cs,
        class_id,
        arity: 3,
        slow,
        ctx,
    };
    let found = probe_ways(
        b,
        &site,
        |b, kind| {
            b.ins().icmp_imm_u(
                IntCC::Equal,
                kind,
                vn_types::chunk::ICKind::SLOT_METHOD as i64,
            )
        },
        |b, way| {
            let slot = match target {
                InvokeTarget::Slot(_) => key_v,
                InvokeTarget::Selector(_) => {
                    let m = cranelift_codegen::ir::MemFlagsData::trusted();
                    b.ins().uload16(types::I64, m, way.entry, 4)
                }
            };
            vec![way.class, way.id, slot]
        },
    );
    let (class, slot_v) = (found[0], found[2]);
    let slow_path = |b: &mut FunctionBuilder| -> Result<Value, String> {
        let entry = call_helper(
            b,
            ctx.cc,
            match target {
                InvokeTarget::Slot(_) => ctx.helpers.jit_invoke_slot_window,
                InvokeTarget::Selector(_) => ctx.helpers.jit_interface_invoke_window,
            },
            &[ectx, rt, rp, key_v, cs_v, window, total, out],
        );
        store::drop_home_addrs(ctx);
        run_entered_or(b, ctx, entry, out)
    };
    let lay = &ctx.helpers.call_layout;
    let vt_len = b
        .ins()
        .load(types::I64, m, class, lay.class_vtable_len_off as i32);
    let in_range = b.ins().icmp(IntCC::UnsignedLessThan, slot_v, vt_len);
    let direct_blk = b.create_block();
    let slow_blk = cold_block(b);
    b.ins().brif(in_range, direct_blk, &[], slow_blk, &[]);

    b.switch_to_block(direct_blk);
    let method = vtable_method(b, ctx, class, slot_v);
    let call = NativeCall {
        callee: method,
        receiver,
        args,
        dest,
    };
    let landed = native_entry::emit(b, ctx, values, call, |b| slow_path(b))?;
    let boxed = boxed_landing(b, ctx, dest, landed);
    b.ins().jump(merge, &[boxed.into()]);

    b.switch_to_block(slow_blk);
    let reason = code(b, SlowCall::SlotOutOfRange);
    note(b, ctx, reason)?;
    let boxed = slow_path(b)?;
    b.ins().jump(merge, &[boxed.into()]);

    enter_noted(b, ctx, slow)?;
    let boxed = slow_path(b)?;
    b.ins().jump(merge, &[boxed.into()]);

    b.switch_to_block(merge);
    Ok(b.block_params(merge)[0])
}
