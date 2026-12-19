use cranelift_codegen::ir::{types, Block, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::register_meta::SlotKind;

use super::super::native_abi::{NativeClass, NativeShape};
use super::context::{BlockJob, Shared};
use super::frame_policy::may_push_frame;
use super::{cfg, exceptions, globals, heap, scalar, store, term, Ctx};
use vn_jit_image::Activation;
use vn_types::ssa::{BlockId, ValueId};

pub(super) fn lower_block(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    view: &[Option<Block>],
    hoisted: &mut std::collections::BTreeSet<(usize, u32)>,
    shared: &Shared<'_>,
    job: BlockJob,
) -> Result<(), String> {
    let blk = &shared.mir.blocks[job.ssa_idx];
    exceptions::set_block_stack(ctx, job.ssa_idx);
    ctx.emitting_block.set(job.ssa_idx);
    let saved = if shared.landing_live.contains_key(&job.ssa_idx) {
        Some(values.to_vec())
    } else {
        None
    };
    if !(job.rpo_n == 0 && job.is_call_entry) {
        b.switch_to_block(job.clif_blk);
    }

    if let Some(live) = shared.landing_live.get(&job.ssa_idx)
        && ctx.frame.is_some()
    {
        for &v in live {
            let x = store::load_home_value(b, ctx, ctx.mir.reg(v), ctx.mir.value_ty(v))?;
            store::define(b, ctx, values, v, x);
        }
        if let Some(frame) = &ctx.frame {
            let zero = b.ins().iconst(types::I64, 0);
            b.ins().store(
                cranelift_codegen::ir::MemFlagsData::trusted(),
                zero,
                frame.exec_ctx,
                ctx.helpers.jit_error_flag_offset as i32,
            );
        }
    }

    store::drop_home_addrs(ctx);

    let params: Vec<Value> = b.block_params(job.clif_blk).to_vec();
    let mut word = ctx.arg_word_base;
    for (k, &p) in blk.params.iter().enumerate() {
        let kind = shared.mir.value_ty(p);
        let pv = if job.is_call_entry {
            entry_param(b, ctx, shared.shape, &params, &mut word, k, kind)?
        } else {
            params[k]
        };
        store::define(b, ctx, values, p, pv);
        ctx.views.forget(b, p);
    }
    if shared.landing_live.contains_key(&job.ssa_idx) {
        let err_val = ctx
            .pure_try
            .borrow()
            .landing_error
            .get(&job.ssa_idx)
            .copied()
            .ok_or_else(|| format!("from_mir: landing {} without error value", job.ssa_idx))?;
        let err_param = params
            .get(blk.params.len())
            .copied()
            .ok_or_else(|| format!("from_mir: landing {} without error param", job.ssa_idx))?;
        b.declare_value_needs_stack_map(err_param);
        store::define(b, ctx, values, err_val, err_param);
    }

    let old_elide = ctx.elide.replace(job.elide_flag);
    let mut fwd: std::collections::BTreeMap<(ValueId, u16), ValueId> = Default::default();
    let canon = |o: ValueId| -> ValueId {
        shared
            .global_src
            .get(&o)
            .map(|s| ValueId(0x8000_0000u32 | s))
            .unwrap_or(o)
    };
    let polls = |target: BlockId| {
        shared.rpo_pos[target.0 as usize] <= shared.rpo_pos[job.ssa_idx]
            && cfg::loop_may_collect(shared.mir, shared.preds, target.0 as usize, job.ssa_idx)
    };
    *ctx.pending_cmp.borrow_mut() = None;
    ctx.fuse_ok.set(
        !job.skip_term
            && matches!(
                &blk.term,
                vn_types::ssa::SsaTerm::Branch { then_blk, else_blk, .. }
                    if !polls(*then_blk) && !polls(*else_blk)
            ),
    );
    for inst in &blk.insts {
        if let vn_types::ssa::SsaOp::GetFixedField { object, slot, .. } = &inst.op {
            let k = (canon(*object), *slot);
            if let (Some(d), Some(&src)) = (inst.def(), fwd.get(&k))
                && ctx.mir.value_ty(d) == ctx.mir.value_ty(src)
            {
                let v = store::load_value(b, ctx, values, src)?;
                ctx.views.forget(b, d);
                store::define(b, ctx, values, d, v);
                continue;
            }
        }
        if let (Some(d), vn_types::ssa::SsaOp::LoadGlobalIdx(slot)) = (inst.def(), &inst.op) {
            let mut best: Option<((usize, u32), usize)> = None;
            for &(h, s) in hoisted.iter() {
                if s != *slot {
                    continue;
                }
                let Some(bd) = shared.loop_bodies.get(&h) else {
                    continue;
                };
                if !bd.contains(&job.ssa_idx) {
                    continue;
                }
                match &best {
                    Some((_, bs)) if *bs <= bd.len() => {}
                    _ => best = Some(((h, s), bd.len())),
                }
            }
            if let Some((key, _)) = best {
                let v = b.use_var(shared.hoist_vars[&key]);
                store::land(b, ctx, values, Some(d), store::Out::Boxed(v))?;
                continue;
            }
        }
        if let (vn_types::ssa::SsaOp::Call { .. }, Some(d)) = (&inst.op, inst.def())
            && ctx.fused_awaits.contains_key(&d)
        {
            continue;
        }
        if let (vn_types::ssa::SsaOp::CallDirect { .. }, Some(d)) = (&inst.op, inst.def())
            && ctx.fused_awaits.contains_key(&d)
        {
            continue;
        }
        if matches!(inst.op, vn_types::ssa::SsaOp::CatchParam) {
            continue;
        }
        if let Some(d) = inst.def() {
            ctx.views.forget(b, d);
        }
        ctx.site_ip.set(inst.ip);
        b.set_srcloc(cranelift_codegen::ir::SourceLoc::new(inst.ip));
        if super::frame_policy::may_push_frame(ctx, &inst.op) {
            super::exceptions::note_site(b, ctx);
        }
        match scalar::emit_inst(b, ctx, values, inst)? {
            Some(out) => store::land(b, ctx, values, inst.def(), out)?,
            None if inst.def().is_some() => {
                return Err(format!("from_mir: {:?} defines no value", inst.op));
            }
            None => {}
        }
        if let Some(d) = inst.def()
            && ctx.try_live.contains(&d)
        {
            debug_assert!(ctx.frame.is_some());
            let boxed = heap::boxed_value(b, ctx, values, d)?;
            store::home_store(b, ctx, ctx.mir.reg(d), boxed)?;
        }
        if let vn_types::ssa::SsaOp::GetFixedField { object, slot, .. } = &inst.op {
            if let Some(d) = inst.def() {
                fwd.insert((canon(*object), *slot), d);
            }
        } else if let vn_types::ssa::SsaOp::SetFixedField {
            object,
            value,
            slot,
            ..
        } = &inst.op
        {
            fwd.insert((canon(*object), *slot), *value);
        } else if let vn_types::ssa::SsaOp::StoreGlobalIdx { slot, .. } = &inst.op {
            let g = 0x8000_0000u32 | slot;
            fwd.retain(|k, _| k.0 .0 != g);
            ctx.views.invalidate_global(b, *slot);
            hoisted.retain(|(_, s)| s != slot);
        } else if !matches!(&inst.op, vn_types::ssa::SsaOp::LoadGlobalIdx(..))
            && !super::view_invalidation::keeps_views(shared.mir, &inst.op)
        {
            fwd.clear();
            ctx.views.clear_instances(b);
            hoisted.clear();
        }
        if !super::view_invalidation::keeps_views(shared.mir, &inst.op) {
            ctx.views.clear(b);
        }
        if may_push_frame(ctx, &inst.op) {
            store::drop_home_addrs(ctx);
        }
    }
    ctx.elide.set(old_elide);
    ctx.fuse_ok.set(false);

    if !job.is_clone
        && let Some(hh) = shared.hoist_at.get(&job.ssa_idx)
        && ctx.frame.is_some()
    {
        for (h, slot) in hh {
            if hoisted.contains(&(*h, *slot)) {
                continue;
            }
            let v = globals::emit_load(b, ctx, *slot, globals::Region::Module)?;
            b.def_var(shared.hoist_vars[&(*h, *slot)], v);
            hoisted.insert((*h, *slot));
        }
    }

    if job.do_prefill
        && let Some(objects) = shared.pins.get(&job.ssa_idx)
    {
        super::pinned::prefill(b, ctx, values, objects)?;
    }
    if !job.skip_term {
        term::emit_term(b, ctx, view, values, &blk.term, polls)?;
    }
    if !job.keep_defs
        && let Some(saved) = saved
    {
        for (slot, cur) in values.iter_mut().enumerate() {
            if saved[slot].is_some() {
                *cur = saved[slot];
            }
        }
    }
    Ok(())
}

fn entry_param(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    shape: &NativeShape,
    params: &[Value],
    word: &mut usize,
    k: usize,
    kind: SlotKind,
) -> Result<Value, String> {
    let declared = ctx.proto.param_kinds[k];
    let mismatch =
        || format!("from_mir: parameter {k} is {kind:?} in the SSA but {declared:?} in the ABI");
    match ctx.activation {
        Activation::Native => {
            let class = crate::clif::native_abi::NativeClass::of(shape.params[1 + k]);
            let at = *word;
            *word += class.words();
            match class {
                NativeClass::Boxed => {
                    let boxed = b.ins().iconcat(params[at], params[at + 1]);
                    if store::is_heap(kind) {
                        Ok(boxed)
                    } else {
                        heap::unbox_dest(b, kind, boxed)
                    }
                }
                NativeClass::Word | NativeClass::Float if declared == kind => Ok(params[at]),
                NativeClass::Word | NativeClass::Float => Err(mismatch()),
            }
        }
        Activation::Framed => {
            if !matches!(
                declared,
                SlotKind::Int
                    | SlotKind::U64
                    | SlotKind::Float
                    | SlotKind::Bool
                    | SlotKind::Char
                    | SlotKind::Variant
            ) {
                store::load_home_value(b, ctx, 1 + k as u32, kind)
            } else if declared != kind {
                Err(mismatch())
            } else {
                Ok(params[4 + k])
            }
        }
    }
}
