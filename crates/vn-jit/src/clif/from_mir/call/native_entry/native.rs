use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::register_meta::SlotKind;

use super::super::super::super::emit::{HEAP_KIND, KIND_MASK};
use super::super::super::super::native_abi::NativeShape;
use super::super::super::store::{clif_ty, drop_home_addrs};
use super::super::super::{heap, Ctx, Out};
use super::super::slow_note::{because, code, enter_noted, note, note_callee, noted_block};
use vn_jit_image::{SlowCall, NATIVE_FRAMELESS};
use vn_types::ssa::ValueId;

use super::*;
pub(crate) struct NativeCall<'a> {
    pub callee: Value,
    pub receiver: Value,
    pub args: &'a [ValueId],
    pub dest: Option<ValueId>,
}

pub(crate) fn emit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    call: NativeCall<'_>,
    slow: impl FnOnce(&mut FunctionBuilder) -> Result<Value, String>,
) -> Result<Out, String> {
    let lay = &ctx.helpers.call_layout;
    let m = MemFlagsData::trusted();
    let dest_kind = call
        .dest
        .map(|d| ctx.mir.value_ty(d))
        .unwrap_or(SlotKind::Dynamic);
    let arg_kinds: Vec<SlotKind> = call.args.iter().map(|v| ctx.mir.value_ty(*v)).collect();
    let Declared { shape, rest } =
        declared_shape(ctx, &arg_kinds, dest_kind).unwrap_or_else(|| Declared {
            shape: NativeShape::new(&arg_kinds, dest_kind),
            rest: None,
        });
    let Some(id) = shape.id() else {
        let reason = code(b, SlowCall::UnsupportedShape);
        note(b, ctx, reason)?;
        return Ok(Out::Boxed(slow(b)?));
    };

    let merge = b.create_block();
    b.append_block_param(
        merge,
        clif_ty(dest_kind).ok_or("from_mir: unsupported call destination")?,
    );
    let slow_blk = noted_block(b);

    let (ctag, cpayload) = b.ins().isplit(call.callee);
    let kind = b.ins().band_imm_u(ctag, KIND_MASK);
    let is_heap_ref = b.ins().icmp_imm_u(IntCC::Equal, kind, HEAP_KIND);
    let walk = b.create_block();
    let not_closure = because(b, SlowCall::CalleeNotClosure);
    b.ins()
        .brif(is_heap_ref, walk, &[], slow_blk, &[not_closure]);

    b.switch_to_block(walk);
    let slot = cpayload;
    let slot_tag = b.ins().uload8(
        types::I64,
        m,
        slot,
        ctx.helpers.array_layout.kind_off as i32,
    );
    let is_closure = b
        .ins()
        .icmp_imm_u(IntCC::Equal, slot_tag, lay.closure_tag as i64);
    let read = b.create_block();
    let not_closure = because(b, SlowCall::CalleeNotClosure);
    b.ins()
        .brif(is_closure, read, &[], slow_blk, &[not_closure]);

    b.switch_to_block(read);
    let control = b
        .ins()
        .load(types::I64, m, slot, lay.closure_payload_off as i32);
    let closure = b.ins().iadd_imm_u(control, lay.rc_value_off as i64);
    let proto_control = b
        .ins()
        .load(types::I64, m, closure, lay.closure_proto_off as i32);
    let proto = b.ins().iadd_imm_u(proto_control, lay.rc_value_off as i64);
    let entry = b
        .ins()
        .load(types::I64, m, proto, lay.proto_native_off as i32);
    let sig = b
        .ins()
        .load(types::I64, m, proto, lay.proto_native_sig_off as i32);
    let epoch = b
        .ins()
        .load(types::I64, m, proto, lay.proto_epoch_off as i32);
    let has_entry = b.ins().icmp_imm_u(IntCC::NotEqual, entry, 0);
    let sig_core = b.ins().band_imm_u(sig, !NATIVE_FRAMELESS as i64);
    let same_sig = b.ins().icmp_imm_u(IntCC::Equal, sig_core, id as i64);
    let baked_epoch = crate::clif::reloc::abs_value(b, vn_jit_image::AbsSym::Epoch);
    let same_epoch = b.ins().icmp(IntCC::Equal, epoch, baked_epoch);
    let matched = b.ins().band(same_sig, same_epoch);
    let enter = b.ins().band(has_entry, matched);
    let entered = b.create_block();
    let rejected = cold_block(b);
    b.ins().brif(enter, entered, &[], rejected, &[]);

    b.switch_to_block(rejected);
    let signature = code(b, SlowCall::SignatureMismatch);
    let stale = code(b, SlowCall::StaleEpoch);
    let missing = code(b, SlowCall::CalleeNotNative);
    let compiled_reason = b.ins().select(same_sig, stale, signature);
    let reason = b.ins().select(has_entry, compiled_reason, missing);
    let expected = b.ins().iconst(types::I64, id as i64);
    note_callee(b, ctx, reason, proto, expected)?;
    let fallback_blk = cold_block(b);
    b.ins().jump(fallback_blk, &[]);

    b.switch_to_block(entered);
    let target = Compiled {
        entry,
        closure,
        signature: sig,
        receiver: call.receiver,
        args: call.args,
        shape: &shape,
        rest,
    };
    let direct = enter_compiled(b, ctx, values, &target, dest_kind)?;
    b.ins().jump(merge, &[direct.into()]);

    enter_noted(b, ctx, slow_blk)?;
    b.ins().jump(fallback_blk, &[]);

    b.switch_to_block(fallback_blk);
    let boxed = slow(b)?;
    let fallback = heap::unbox_checked(b, ctx, dest_kind, boxed)?;
    drop_home_addrs(ctx);
    b.ins().jump(merge, &[fallback.into()]);

    b.switch_to_block(merge);
    Ok(Out::Native(b.block_params(merge)[0]))
}
