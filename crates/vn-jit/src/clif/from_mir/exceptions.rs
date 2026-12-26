use super::super::native_abi::{NativeClass, NativeShape};
use super::{heap, home_store, Ctx};
use crate::clif::emit::{cold_block, Site};
use cranelift_codegen::ir::{types, Block, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_jit_image::Activation;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;

fn current_landing(ctx: &Ctx<'_>) -> Option<(usize, Block)> {
    let st = ctx.pure_try.borrow();
    let h = *st.stack.last()?;
    let blk = *st.clif_map.get(&h)?;
    Some((h, blk))
}

fn err_ret(ctx: &Ctx<'_>) -> Option<Block> {
    ctx.pure_try.borrow().err_ret
}

pub(super) fn set_block_stack(ctx: &Ctx<'_>, ssa_idx: usize) {
    let entry = ctx
        .pure_try
        .borrow()
        .entry_stacks
        .get(ssa_idx)
        .cloned()
        .unwrap_or_default();
    ctx.pure_try.borrow_mut().stack = entry;
}

pub(super) fn landing_error(ctx: &Ctx<'_>, handler: usize) -> Result<ValueId, String> {
    ctx.pure_try
        .borrow()
        .landing_error
        .get(&handler)
        .copied()
        .ok_or_else(|| format!("from_mir: landing {handler} without error value"))
}

pub(super) fn hand_over_handlers(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    block: usize,
) -> Result<(), String> {
    let handlers = ctx.pure_try.borrow().entry_stacks[block].clone();
    for handler in handlers {
        let catch = ctx
            .mir
            .catch_of(vn_types::ssa::BlockId(handler as u32))
            .ok_or_else(|| format!("from_mir: handler {handler} without catch entry"))?;
        let error = landing_error(ctx, handler)?;
        let catch_ip = b.ins().iconst(types::I64, i64::from(catch.ip));
        let err_reg = b.ins().iconst(types::I64, i64::from(ctx.mir.reg(error)));
        super::super::emit::call_helper_void(
            b,
            ctx.cc,
            ctx.helpers.push_try,
            &[ctx.exec_ctx, catch_ip, err_reg],
        );
    }
    Ok(())
}

pub(super) fn emit_try(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    catch_ip: u32,
    live: &[ValueId],
) -> Result<(), String> {
    let fr = ctx.frame_for("try/throw")?;
    let _ = fr;
    for &v in live {
        let boxed = heap::boxed_value(b, ctx, values, v)?;
        home_store(b, ctx, ctx.mir.reg(v), boxed)?;
    }
    let e = ctx
        .mir
        .catch_at(catch_ip as usize)
        .ok_or_else(|| format!("from_mir: no catch entry at ip {catch_ip}"))?;
    let h = e.block.0 as usize;
    ctx.pure_try.borrow_mut().stack.push(h);
    Ok(())
}

pub(super) fn emit_pop_try(b: &mut FunctionBuilder, ctx: &Ctx<'_>) -> Result<(), String> {
    let _ = b;
    let mut st = ctx.pure_try.borrow_mut();
    st.stack
        .pop()
        .ok_or_else(|| "from_mir: poptry without try".to_owned())?;
    Ok(())
}

pub(super) fn emit_throw(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    value: ValueId,
) -> Result<(), String> {
    let boxed = heap::boxed_value(b, ctx, values, value)?;
    emit_throw_boxed(b, ctx, boxed)
}

pub(super) fn emit_throw_boxed(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    boxed: Value,
) -> Result<(), String> {
    note_site(b, ctx);
    let (tag, payload) = b.ins().isplit(boxed);
    super::super::emit::call_helper_void(
        b,
        ctx.cc,
        ctx.helpers.stamp_throw,
        &[ctx.exec_ctx, tag, payload],
    );
    if let Some((_, landing)) = current_landing(ctx) {
        b.ins().jump(landing, &[boxed.into()]);
        Ok(())
    } else {
        let fr = ctx.frame_for("try/throw")?;
        let ectx = fr.exec_ctx;
        b.ins().store(
            MemFlagsData::trusted(),
            boxed,
            ectx,
            ctx.helpers.jit_native_result_offset as i32,
        );
        let one = b.ins().iconst(types::I64, 1);
        b.ins().store(
            MemFlagsData::trusted(),
            one,
            ectx,
            ctx.helpers.jit_error_flag_offset as i32,
        );
        let err =
            err_ret(ctx).ok_or_else(|| "from_mir: throw without handler nor err_ret".to_owned())?;
        b.ins().jump(err, &[]);
        Ok(())
    }
}

pub(super) fn site(ctx: &Ctx<'_>) -> Option<Site> {
    let ip = ctx.site_ip.get();
    if ctx.frame.is_none() {
        return Some(Site::Unframed {
            closure: ctx.running,
            ip,
            enter: ctx.helpers.jit_enter_raise,
            leave: ctx.helpers.jit_leave_raise,
        });
    }
    (ip != 0).then_some(Site::Framed {
        offset: ctx.helpers.jit_site_ip_offset,
        ip,
    })
}

pub(super) fn note_site(b: &mut FunctionBuilder, ctx: &Ctx<'_>) {
    if let Some(site) = site(ctx).filter(|_| ctx.frame.is_some()) {
        super::super::emit::enter_site(b, ctx.cc, ctx.exec_ctx, &site);
    }
}

pub(super) fn clear_error_flag(b: &mut FunctionBuilder, ctx: &Ctx<'_>) -> Result<(), String> {
    let zero = b.ins().iconst(types::I64, 0);
    b.ins().store(
        MemFlagsData::trusted(),
        zero,
        ctx.exec_ctx,
        ctx.helpers.jit_error_flag_offset as i32,
    );
    Ok(())
}

pub(super) fn check_error_branch(b: &mut FunctionBuilder, ctx: &Ctx<'_>) -> Result<(), String> {
    let ectx = ctx.exec_ctx;
    let flag = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        ectx,
        ctx.helpers.jit_error_flag_offset as i32,
    );
    let (landing, err) = ctx.exits(b);
    let cont = crate::clif::emit::following_block(b);
    match (landing, err) {
        (Some(t), _) => {
            let err_blk = cold_block(b);
            b.ins().brif(flag, err_blk, &[], cont, &[]);
            b.switch_to_block(err_blk);
            let boxed = crate::clif::emit::load_native_result(b, ctx.helpers, ectx);
            b.declare_value_needs_stack_map(boxed);
            let zero = b.ins().iconst(types::I64, 0);
            b.ins().store(
                MemFlagsData::trusted(),
                zero,
                ectx,
                ctx.helpers.jit_error_flag_offset as i32,
            );
            b.ins().jump(t, &[boxed.into()]);
            b.switch_to_block(cont);
        }
        (None, Some(e)) => {
            b.ins().brif(flag, e, &[], cont, &[]);
            b.switch_to_block(cont);
        }
        (None, None) => {}
    }
    Ok(())
}

pub(super) fn leave_if_suspended(b: &mut FunctionBuilder, ctx: &Ctx<'_>) {
    let suspended = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        ctx.exec_ctx,
        ctx.helpers.jit_suspended_offset as i32,
    );
    let leave = cold_block(b);
    let stay = b.create_block();
    b.ins().brif(suspended, leave, &[], stay, &[]);
    b.switch_to_block(leave);
    emit_placeholder_return(b, ctx);
    b.switch_to_block(stay);
}

pub(super) fn call_checked(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    helper: usize,
    args: &[Value],
) -> Result<(), String> {
    let site = site(ctx);
    if let Some(site) = &site {
        super::super::emit::enter_site(b, ctx.cc, ctx.exec_ctx, site);
    }
    clear_error_flag(b, ctx)?;
    super::super::emit::call_helper_void(b, ctx.cc, helper, args);
    if let Some(site) = &site {
        super::super::emit::leave_site(b, ctx.cc, ctx.exec_ctx, site);
    }
    check_error_branch(b, ctx)
}

pub(super) fn call_checked_value(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    helper: usize,
    args: &[Value],
) -> Result<Value, String> {
    let site = site(ctx);
    if let Some(site) = &site {
        super::super::emit::enter_site(b, ctx.cc, ctx.exec_ctx, site);
    }
    clear_error_flag(b, ctx)?;
    let v = super::super::emit::call_helper(b, ctx.cc, helper, args);
    if let Some(site) = &site {
        super::super::emit::leave_site(b, ctx.cc, ctx.exec_ctx, site);
    }
    check_error_branch(b, ctx)?;
    Ok(v)
}

pub(super) fn try_live_set(mir: &vn_types::mir::MirProto) -> rustc_hash::FxHashSet<ValueId> {
    let mut set = rustc_hash::FxHashSet::default();
    for blk in &mir.blocks {
        for inst in &blk.insts {
            if let Some(landing) = inst.try_landing() {
                set.extend(landing.live.iter().copied());
            }
        }
    }
    set
}

pub(super) fn emit_pure_err_ret(b: &mut FunctionBuilder, ctx: &Ctx<'_>) -> Result<(), String> {
    let st = ctx.pure_try.borrow();
    let Some(err_ret) = st.err_ret else {
        return Ok(());
    };
    drop(st);
    b.switch_to_block(err_ret);
    emit_placeholder_return(b, ctx);
    Ok(())
}

pub(super) fn emit_placeholder_return(b: &mut FunctionBuilder, ctx: &Ctx<'_>) {
    match ctx.activation {
        Activation::Framed => match ctx.proto.return_kind {
            SlotKind::Int | SlotKind::U64 | SlotKind::Bool | SlotKind::Char | SlotKind::Variant => {
                let z = b.ins().iconst(types::I64, 0);
                b.ins().return_(&[z]);
            }
            SlotKind::Float | SlotKind::F32 => {
                let z = b.ins().f64const(0.0);
                b.ins().return_(&[z]);
            }
            SlotKind::Str | SlotKind::Ref | SlotKind::Dynamic => {
                b.ins().return_(&[]);
            }
        },
        Activation::Native => {
            let shape = NativeShape::of_proto(ctx.proto);
            match crate::clif::native_abi::NativeClass::of(shape.ret) {
                NativeClass::Word => {
                    let z = b.ins().iconst(types::I64, 0);
                    b.ins().return_(&[z]);
                }
                NativeClass::Float => {
                    let z = b.ins().f64const(0.0);
                    b.ins().return_(&[z]);
                }
                NativeClass::Boxed => {
                    let tag = b
                        .ins()
                        .iconst(types::I64, vn_types::vm_value::KIND_NULL as i64);
                    let pay = b.ins().iconst(types::I64, 0);
                    b.ins().return_(&[tag, pay]);
                }
            }
        }
    }
}
