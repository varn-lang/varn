use cranelift_codegen::ir::{InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::super::emit::call_helper;
use super::super::super::{heap, props, store, Ctx};
use super::super::direct::{entry_out_slot, run_entered_or};
use super::super::invoke::boxed_window;
use super::super::native_entry::{self, NativeCall};
use super::super::slow_note::{code, enter_noted, note, noted_block};
use super::cache::{boxed_landing, instance_class, probe_ways, vtable_method, Site};
use super::probe::{emit_is_str, str_probe};
use vn_jit_image::SlowCall;
use vn_types::ssa::ValueId;

use vn_core::intrinsic_ops::StrProbe;

pub(crate) fn emit_method_call(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    recv: ValueId,
    name: &str,
    args: &[ValueId],
    cs: u16,
    dest: Option<ValueId>,
) -> Result<Value, String> {
    use cranelift_codegen::ir::condcodes::IntCC;
    use cranelift_codegen::ir::types;
    let frame = ctx.frame_for("method call")?;
    let receiver = heap::boxed_value(b, ctx, values, recv)?;
    let window = boxed_window(b, ctx, values, receiver, args)?;
    let name_v = b
        .ins()
        .iconst(types::I64, props::str_idx(ctx, name)? as i64);
    let cs_v = b.ins().iconst(types::I64, i64::from(cs));
    let total = b.ins().iconst(types::I64, (args.len() + 1) as i64);

    let slow = noted_block(b);
    let merge = b.create_block();
    b.append_block_param(merge, types::I128);
    let out = entry_out_slot(b);

    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let ectx = frame.exec_ctx;

    if let Some(probe) = StrProbe::of(name).filter(|_| args.len() == 1) {
        let arg0 = b.ins().load(types::I128, m, window, 16);
        let (at, ap) = b.ins().isplit(arg0);
        let (rt0, rp0) = b.ins().isplit(receiver);
        let inst_entry = b.create_block();
        let arg_check = b.create_block();
        let str_go = b.create_block();
        emit_is_str(
            b,
            &ctx.helpers.array_layout,
            rt0,
            rp0,
            arg_check,
            inst_entry,
        );
        b.switch_to_block(arg_check);
        emit_is_str(b, &ctx.helpers.array_layout, at, ap, str_go, inst_entry);
        b.switch_to_block(str_go);
        let boxed = str_probe(b, ctx, probe, (rt0, rp0), (at, ap))?;
        b.ins().jump(merge, &[boxed.into()]);
        b.switch_to_block(inst_entry);
    }

    let (rt, rp) = b.ins().isplit(receiver);
    let class_id = instance_class(b, ctx, (rt, rp), cs, slow);
    let site = Site {
        closure: frame.closure,
        cs,
        class_id,
        arity: 5,
        slow,
        ctx,
    };
    let found = probe_ways(
        b,
        &site,
        |b, kind| {
            let is_native = b.ins().icmp_imm_u(
                IntCC::Equal,
                kind,
                vn_types::chunk::ICKind::NATIVE_VTABLE_METHOD as i64,
            );
            let is_vm = b.ins().icmp_imm_u(
                IntCC::Equal,
                kind,
                vn_types::chunk::ICKind::VM_VTABLE_METHOD as i64,
            );
            b.ins().bor(is_native, is_vm)
        },
        |b, way| {
            let m = cranelift_codegen::ir::MemFlagsData::trusted();
            let slot = b.ins().uload16(types::I64, m, way.entry, 4);
            let version = b.ins().uload8(types::I64, m, way.entry, 7);
            vec![way.class, way.id, slot, way.kind, version]
        },
    );
    let (class, id, slot16, kc, ver8) = (found[0], found[1], found[2], found[3], found[4]);
    let cached = |b: &mut FunctionBuilder| -> Result<Value, String> {
        let entry = call_helper(
            b,
            ctx.cc,
            ctx.helpers.jit_call_method_cached_window,
            &[
                ectx, class, id, slot16, kc, ver8, name_v, cs_v, window, total, out,
            ],
        );
        store::drop_home_addrs(ctx);
        run_entered_or(b, ctx, entry, out)
    };
    let lay = &ctx.helpers.call_layout;
    let is_vm = b.ins().icmp_imm_u(
        IntCC::Equal,
        kc,
        vn_types::chunk::ICKind::VM_VTABLE_METHOD as i64,
    );
    let ver_now = b
        .ins()
        .uload8(types::I64, m, class, lay.class_vtable_version_off as i32);
    let same_ver = b.ins().icmp(IntCC::Equal, ver_now, ver8);
    let vt_len = b
        .ins()
        .load(types::I64, m, class, lay.class_vtable_len_off as i32);
    let in_range = b.ins().icmp(IntCC::UnsignedLessThan, slot16, vt_len);
    let current = b.ins().band(same_ver, in_range);
    let direct = b.ins().band(is_vm, current);
    let native_blk = b.create_block();
    let cached_blk = b.create_block();
    b.ins().brif(direct, native_blk, &[], cached_blk, &[]);

    b.switch_to_block(native_blk);
    let method = vtable_method(b, ctx, class, slot16);
    let call = NativeCall {
        callee: method,
        receiver,
        args,
        dest,
    };
    let landed = native_entry::emit(b, ctx, values, call, |b| cached(b))?;
    let boxed = boxed_landing(b, ctx, dest, landed);
    b.ins().jump(merge, &[boxed.into()]);

    b.switch_to_block(cached_blk);
    let reason = code(b, SlowCall::StaleVtable);
    note(b, ctx, reason)?;
    let boxed = cached(b)?;
    b.ins().jump(merge, &[boxed.into()]);

    enter_noted(b, ctx, slow)?;
    let entry = call_helper(
        b,
        ctx.cc,
        ctx.helpers.jit_call_method_window,
        &[frame.exec_ctx, name_v, cs_v, window, total, out],
    );
    store::drop_home_addrs(ctx);
    let res = run_entered_or(b, ctx, entry, out)?;
    b.ins().jump(merge, &[res.into()]);

    b.switch_to_block(merge);
    Ok(b.block_params(merge)[0])
}
