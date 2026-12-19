use std::collections::BTreeMap;

use cranelift_codegen::ir::{types, Block, BlockArg, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::mir::MirProto;
use vn_types::ssa::{SsaTerm, ValueId};

use super::block::lower_block;
use super::context::{BlockJob, Shared, VersionSel};
use super::range_versioning::VersionPlan;
use super::{cfg, store, Ctx};

pub(super) struct VersionClones {
    fast: BTreeMap<usize, Block>,
    slow: BTreeMap<usize, Block>,
    fast_view: Vec<Option<Block>>,
    slow_view: Vec<Option<Block>>,
}

pub(super) fn build_clones(
    b: &mut FunctionBuilder,
    mir: &MirProto,
    plans: &[VersionPlan],
    preds: &[Vec<usize>],
    rpo_pos: &[usize],
    reached: &[bool],
    blocks: &[Option<Block>],
) -> Result<Vec<VersionClones>, String> {
    let mut vmaps: Vec<VersionClones> = Vec::new();
    for pl in plans {
        let body = cfg::loop_body(preds, rpo_pos, reached, pl.header);
        let mut fast = BTreeMap::new();
        let mut slow = BTreeMap::new();
        for s in &body {
            for (map, _) in [(&mut fast, true), (&mut slow, false)] {
                let cb = b.create_block();
                for &p in &mir.blocks[*s].params {
                    let ty = store::clif_ty(mir.value_ty(p))
                        .ok_or("from_mir: unsupported block param")?;
                    b.append_block_param(cb, ty);
                }
                map.insert(*s, cb);
            }
        }
        let mut fast_view = blocks.to_vec();
        let mut slow_view = blocks.to_vec();
        for (s, c) in &fast {
            fast_view[*s] = Some(*c);
        }
        for (s, c) in &slow {
            slow_view[*s] = Some(*c);
        }
        vmaps.push(VersionClones {
            fast,
            slow,
            fast_view,
            slow_view,
        });
    }
    Ok(vmaps)
}

pub(super) fn emit_version_guard(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    mir: &MirProto,
    plan: &VersionPlan,
    vm: &VersionClones,
) -> Result<(), String> {
    use cranelift_codegen::ir::condcodes::IntCC;
    let mut ok = b.ins().iconst(types::I64, 1);
    for (object, need) in &plan.guards {
        let view = ctx
            .views
            .of(*object)
            .ok_or("from_mir: version guard without array view")?;
        let len_v = b.use_var(view.len);
        let need_v = b.ins().iconst(types::I64, *need as i64);
        let c = b
            .ins()
            .icmp(IntCC::UnsignedGreaterThanOrEqual, len_v, need_v);
        let c = b.ins().uextend(types::I64, c);
        ok = b.ins().band(ok, c);
    }
    let args: Vec<BlockArg> = match &mir.blocks[plan.preheader].term {
        SsaTerm::Jump { args, .. } => args
            .iter()
            .map(|v| store::load_value(b, ctx, values, *v).map(BlockArg::from))
            .collect::<Result<_, _>>()?,
        SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Branch { .. } | SsaTerm::Unreachable => {
            return Err("from_mir: version preheader without jump".into())
        }
    };
    let fh = vm.fast.get(&plan.header).copied().expect("fast header");
    let sh = vm.slow.get(&plan.header).copied().expect("slow header");
    b.ins().brif(ok, fh, &args, sh, &args);
    Ok(())
}

pub(super) fn lower_versioned(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    emitted: &mut [bool],
    hoisted: &mut std::collections::BTreeSet<(usize, u32)>,
    shared: &Shared<'_>,
    sel: VersionSel<'_>,
) -> Result<(), String> {
    emitted[sel.i] = true;
    let gobjs: Vec<ValueId> = sel.plans[sel.pi].guards.iter().map(|(o, _)| *o).collect();
    if !gobjs
        .iter()
        .all(|o| values[o.0 as usize].is_some() || ctx.carried.contains_key(o))
    {
        let cb = shared.blocks[sel.i].expect("block created");
        return lower_block(
            b,
            ctx,
            values,
            shared.blocks,
            hoisted,
            shared,
            BlockJob {
                ssa_idx: sel.i,
                clif_blk: cb,
                is_call_entry: sel.i == sel.entry,
                do_prefill: true,
                elide_flag: false,
                is_clone: false,
                skip_term: false,
                rpo_n: sel.n,
                keep_defs: false,
            },
        )
        .map_err(|e| format!("{e} [bloque {}]", sel.i));
    }
    let cb = shared.blocks[sel.i].expect("block created");
    lower_block(
        b,
        ctx,
        values,
        shared.blocks,
        hoisted,
        shared,
        BlockJob {
            ssa_idx: sel.i,
            clif_blk: cb,
            is_call_entry: sel.i == sel.entry,
            do_prefill: true,
            elide_flag: false,
            is_clone: false,
            skip_term: true,
            rpo_n: sel.n,
            keep_defs: true,
        },
    )
    .map_err(|e| format!("{e} [preheader {} del plan {}]", sel.i, sel.pi))?;
    super::pinned::prefill(b, ctx, values, &gobjs)
        .map_err(|e| format!("{e} [prefill del plan {}]", sel.pi))?;
    emit_version_guard(
        b,
        ctx,
        values,
        shared.mir,
        &sel.plans[sel.pi],
        &sel.vmaps[sel.pi],
    )
    .map_err(|e| format!("{e} [guard del plan {}]", sel.pi))?;
    let mut fast_order: Vec<(usize, Block)> = sel.vmaps[sel.pi]
        .fast
        .iter()
        .filter(|(s, _)| shared.rpo.contains(s))
        .map(|(s, c)| (*s, *c))
        .collect();
    fast_order.sort_by_key(|(s, _)| shared.rpo_pos[*s]);
    let mut fast_values = values.to_vec();
    for (ssa_b, fast_blk) in fast_order {
        lower_block(
            b,
            ctx,
            &mut fast_values,
            &sel.vmaps[sel.pi].fast_view,
            hoisted,
            shared,
            BlockJob {
                ssa_idx: ssa_b,
                clif_blk: fast_blk,
                is_call_entry: false,
                do_prefill: false,
                elide_flag: true,
                is_clone: true,
                skip_term: false,
                rpo_n: sel.n,
                keep_defs: false,
            },
        )
        .map_err(|e| format!("{e} [clon fast {ssa_b} del plan {}]", sel.pi))?;
        emitted[ssa_b] |= !sel.plans[sel.pi].entered_midway;
    }
    let mut slow_order: Vec<(usize, Block)> = sel.vmaps[sel.pi]
        .slow
        .iter()
        .filter(|(s, _)| shared.rpo.contains(s))
        .map(|(s, c)| (*s, *c))
        .collect();
    slow_order.sort_by_key(|(s, _)| shared.rpo_pos[*s]);
    let mut slow_values = values.to_vec();
    for (ssa_b, slow_blk) in slow_order {
        lower_block(
            b,
            ctx,
            &mut slow_values,
            &sel.vmaps[sel.pi].slow_view,
            hoisted,
            shared,
            BlockJob {
                ssa_idx: ssa_b,
                clif_blk: slow_blk,
                is_call_entry: false,
                do_prefill: false,
                elide_flag: false,
                is_clone: true,
                skip_term: false,
                rpo_n: sel.n,
                keep_defs: false,
            },
        )
        .map_err(|e| format!("{e} [clon slow {ssa_b} del plan {}]", sel.pi))?;
        emitted[ssa_b] |= !sel.plans[sel.pi].entered_midway;
    }
    Ok(())
}
