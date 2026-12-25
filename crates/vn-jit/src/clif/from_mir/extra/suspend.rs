use super::super::super::emit::{call_helper, call_helper_void};
use super::super::heap::{boxed_value, exec_ctx};
use super::super::load_value;
use super::super::store::{home_load, home_store, Out};
use super::super::Ctx;
use super::extra_shared::native;
use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::ssa::{SsaOp, ValueId};

pub(super) fn await_(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    operand: ValueId,
    resume_ip: u32,
    live: &[ValueId],
    dest: Option<ValueId>,
) -> Result<Option<Option<Out>>, String> {
    let ectx = exec_ctx(ctx);
    let h = ctx.helpers;
    let d = dest.ok_or("from_mir: await without dest")?;
    spill(b, ctx, values, live)?;
    let dv = b.ins().iconst(types::I64, i64::from(ctx.mir.reg(d)));
    let rv = b.ins().iconst(types::I64, i64::from(resume_ip));
    match ctx.fused_awaits.get(&operand) {
        Some(FusedAwait { head, args, target }) => {
            let head_v = boxed_value(b, ctx, values, *head)?;
            let window = super::super::call::boxed_window(b, ctx, values, head_v, args)?;
            let total = b.ins().iconst(types::I64, (args.len() + 1) as i64);
            let out = super::super::call::entry_out_slot(b);
            let (helper, member) = match target {
                AwaitTarget::Callee => (h.await_call, None),
                AwaitTarget::Slot(slot) => (h.await_slot, Some(i64::from(*slot))),
                AwaitTarget::Selector(selector) => (h.await_interface, Some(i64::from(*selector))),
            };
            let mut argv = vec![ectx];
            argv.extend(member.map(|m| b.ins().iconst(types::I64, m)));
            argv.extend([window, total, dv, rv, out]);
            let entry = call_helper(b, ctx.cc, helper, &argv);
            let entered = b.create_block();
            let declined = b.create_block();
            let merge = b.create_block();
            let taken =
                b.ins()
                    .icmp_imm_u(cranelift_codegen::ir::condcodes::IntCC::NotEqual, entry, 0);
            b.ins().brif(taken, entered, &[], declined, &[]);
            b.switch_to_block(entered);
            let result = super::super::call::run_awaited(b, ctx, entry, out)?;
            super::super::store::drop_home_addrs(ctx);
            home_store(b, ctx, ctx.mir.reg(d), result)?;
            b.ins().jump(merge, &[]);
            b.switch_to_block(declined);
            super::super::exceptions::leave_if_suspended(b, ctx);
            b.ins().jump(merge, &[]);
            b.switch_to_block(merge);
        }
        None => {
            let v = boxed_value(b, ctx, values, operand)?;
            let (t, p) = b.ins().isplit(v);
            call_helper_void(b, ctx.cc, h.await_helper, &[ectx, t, p, dv, rv]);
            super::super::exceptions::leave_if_suspended(b, ctx);
        }
    }
    super::super::store::drop_home_addrs(ctx);
    super::super::exceptions::check_error_branch(b, ctx)?;
    Ok(Some(Some(Out::Boxed(home_load(b, ctx, ctx.mir.reg(d))?))))
}

pub(in crate::clif::from_mir) enum AwaitTarget {
    Callee,
    Slot(u16),
    Selector(u32),
}

pub(in crate::clif::from_mir) struct FusedAwait {
    head: ValueId,
    args: Vec<ValueId>,
    target: AwaitTarget,
}

fn awaitable(op: &SsaOp) -> Option<FusedAwait> {
    let (head, args, target) =
        if let SsaOp::Call { callee, args, .. } | SsaOp::CallDirect { callee, args, .. } = op {
            (callee, args, AwaitTarget::Callee)
        } else if let SsaOp::InvokeSlot { recv, slot, args } = op {
            (recv, args, AwaitTarget::Slot(*slot))
        } else if let SsaOp::InterfaceInvoke {
            recv,
            selector,
            args,
        } = op
        {
            (recv, args, AwaitTarget::Selector(*selector))
        } else {
            return None;
        };
    Some(FusedAwait {
        head: *head,
        args: args.clone(),
        target,
    })
}

pub(in crate::clif::from_mir) fn fused_await_calls(
    mir: &vn_types::mir::MirProto,
    try_live: &rustc_hash::FxHashSet<ValueId>,
) -> rustc_hash::FxHashMap<ValueId, FusedAwait> {
    let mut fused = rustc_hash::FxHashMap::default();
    for blk in &mir.blocks {
        for pair in blk.insts.windows(2) {
            let (Some(call), Some(d)) = (pair[0].op.source().and_then(awaitable), pair[0].dest)
            else {
                continue;
            };
            let (Some(SsaOp::Await { operand }), Some(vn_types::mir::MirResume { live, .. })) =
                (pair[1].op.source(), &pair[1].resume)
            else {
                continue;
            };
            if *operand == d
                && !live.contains(&d)
                && !try_live.contains(&d)
                && super::super::store::is_heap(mir.value_ty(call.head))
            {
                fused.insert(d, call);
            }
        }
    }
    fused
}

pub(super) fn spawn(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    operand: ValueId,
) -> Result<Option<Option<Out>>, String> {
    let ectx = exec_ctx(ctx);
    let h = ctx.helpers;
    let v = boxed_value(b, ctx, values, operand)?;
    let (t, p) = b.ins().isplit(v);
    call_helper_void(b, ctx.cc, h.spawn, &[ectx, t, p]);
    Ok(Some(Some(Out::Boxed(native(b, ectx, h)))))
}

pub(in crate::clif::from_mir) fn spill(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    live: &[ValueId],
) -> Result<(), String> {
    for &v in live {
        let Ok(x) = load_value(b, ctx, values, v) else {
            continue;
        };
        let boxed = match ctx.mir.value_ty(v) {
            vn_types::register_meta::SlotKind::Int => super::super::super::emit::box_int(b, x),
            vn_types::register_meta::SlotKind::U64 => super::super::super::emit::box_u64(b, x),
            vn_types::register_meta::SlotKind::Float => super::super::super::emit::box_f64(b, x),
            vn_types::register_meta::SlotKind::F32 => super::super::super::emit::box_f32(b, x),
            vn_types::register_meta::SlotKind::Bool => super::super::super::emit::box_bool(b, x),
            vn_types::register_meta::SlotKind::Char => super::super::super::emit::box_char(b, x),
            vn_types::register_meta::SlotKind::Variant => {
                super::super::super::emit::box_variant(b, x)
            }
            vn_types::register_meta::SlotKind::Str
            | vn_types::register_meta::SlotKind::Ref
            | vn_types::register_meta::SlotKind::Dynamic => x,
        };
        home_store(b, ctx, ctx.mir.reg(v), boxed)?;
    }
    Ok(())
}
