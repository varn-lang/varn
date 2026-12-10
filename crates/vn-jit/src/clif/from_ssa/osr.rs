use rustc_hash::FxHashMap;

use cranelift_codegen::ir::{types, Block, BlockArg, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::{FunctionBuilder, Variable};
use std::collections::BTreeMap;
use vn_types::ssa::{BlockId, SsaEntryKind, SsaOp, SsaProto, SsaSecondaryEntry, SsaTerm};

use super::store::{clif_ty, define, is_heap, land, load_home_value};
use super::Ctx;
use vn_types::ssa::ValueId;

pub(super) type Exits<'s> = BTreeMap<usize, &'s SsaSecondaryEntry>;

pub(super) fn region_exits<'s>(
    ssa: &'s SsaProto,
    entry: &SsaSecondaryEntry,
) -> Result<Exits<'s>, String> {
    let whole_rest = Exits::new();
    match entry.kind {
        SsaEntryKind::Loop => {}
        SsaEntryKind::LoopExit | SsaEntryKind::Resume | SsaEntryKind::Catch => {
            return Ok(whole_rest)
        }
    }
    let start = entry.block.0 as usize;
    let all = super::setup::reachability(ssa, ssa.entry.0 as usize, false, &whole_rest)?;
    let Some(body) = all
        .rpo
        .iter()
        .map(|&header| super::cfg::loop_body(&all.preds, &all.rpo_pos, &all.reached, header))
        .filter(|body| body.contains(&start))
        .max_by_key(|body| body.len())
    else {
        return Ok(whole_rest);
    };
    let in_try = |b: usize| !all.full_entry_stacks[b].is_empty();
    let mut exits = Exits::new();
    for (b, blk) in ssa.blocks.iter().enumerate() {
        if !body.contains(&b) {
            continue;
        }
        if in_try(b) || blk.insts.iter().any(|i| i.try_landing().is_some()) {
            return Ok(whole_rest);
        }
        let targets = match &blk.term {
            SsaTerm::Jump { target, .. } => vec![target.0 as usize],
            SsaTerm::Branch {
                then_blk, else_blk, ..
            } => vec![then_blk.0 as usize, else_blk.0 as usize],
            SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => Vec::new(),
        };
        for target in targets.into_iter().filter(|t| !body.contains(t)) {
            match ssa.loop_exit(BlockId(target as u32)) {
                Some(exit) if !in_try(target) => exits.insert(target, exit),
                Some(_) | None => return Ok(whole_rest),
            };
        }
    }
    Ok(exits)
}

pub(super) fn emit_exit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    exit: &SsaSecondaryEntry,
    blk: Block,
) -> Result<(), String> {
    b.switch_to_block(blk);
    super::store::drop_home_addrs(ctx);
    let params: Vec<Value> = b.block_params(blk).to_vec();
    let declared = &ctx.ssa.blocks[exit.block.0 as usize].params;
    for (&p, &value) in declared.iter().zip(&params) {
        define(b, ctx, values, p, value);
    }
    let live: Vec<ValueId> = declared.iter().chain(&exit.live).copied().collect();
    for &v in &live {
        super::load_value(b, ctx, values, v)?;
    }
    super::extra::spill(b, ctx, values, &live)?;
    let resume_at = b.ins().iconst(types::I64, i64::from(exit.ip) + 1);
    b.ins().store(
        MemFlagsData::trusted(),
        resume_at,
        ctx.exec_ctx,
        ctx.helpers.jit_leave_at_offset as i32,
    );
    super::exceptions::emit_placeholder_return(b, ctx);
    Ok(())
}

pub(super) fn carried(
    b: &mut FunctionBuilder,
    ssa: &SsaProto,
    header: &SsaSecondaryEntry,
    reached: &[bool],
) -> FxHashMap<ValueId, Variable> {
    let def = super::cfg::def_blocks(ssa);
    let mut carried = FxHashMap::default();
    for &v in &header.live {
        let kind = ssa.value_ty(v);
        let redefined = def[v.0 as usize].is_some_and(|blk| reached[blk]);
        if redefined && let Some(ty) = clif_ty(kind) {
            let var = b.declare_var(ty);
            if is_heap(kind) {
                b.declare_var_needs_stack_map(var);
            }
            carried.insert(v, var);
        }
    }
    carried
}

pub(super) fn versioned(
    b: &mut FunctionBuilder,
    ssa: &SsaProto,
    plans: &[super::range_versioning::VersionPlan],
    preds: &[Vec<usize>],
    rpo_pos: &[usize],
    reached: &[bool],
) -> FxHashMap<ValueId, Variable> {
    let mut carried = FxHashMap::default();
    for plan in plans {
        for blk in super::cfg::loop_body(preds, rpo_pos, reached, plan.header) {
            let blk = &ssa.blocks[blk];
            let defined = blk
                .params
                .iter()
                .copied()
                .chain(blk.insts.iter().filter_map(|inst| inst.def()));
            for v in defined {
                let kind = ssa.value_ty(v);
                if let Some(ty) = clif_ty(kind) {
                    let var = b.declare_var(ty);
                    if is_heap(kind) {
                        b.declare_var_needs_stack_map(var);
                    }
                    carried.insert(v, var);
                }
            }
        }
    }
    carried
}

pub(super) fn emit_entry(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    header: &SsaSecondaryEntry,
    header_blk: Block,
) -> Result<(), String> {
    let ssa = ctx.ssa;
    let consts: FxHashMap<ValueId, &vn_types::ssa::SsaInst> = ssa
        .blocks
        .iter()
        .flat_map(|blk| blk.insts.iter())
        .filter(|inst| {
            matches!(
                inst.op,
                SsaOp::ConstInt(_) | SsaOp::ConstFloat(_) | SsaOp::ConstBool(_)
            )
        })
        .filter_map(|inst| Some((inst.def()?, inst)))
        .collect();
    for &v in &header.live {
        if let Some(inst) = consts.get(&v) {
            if let Some(out) = super::scalar::emit_inst(b, ctx, values, inst)? {
                land(b, ctx, values, Some(v), out)?;
            }
            continue;
        }
        let x = load_home_value(b, ctx, ssa.reg(v), ssa.value_ty(v))?;
        define(b, ctx, values, v, x);
    }
    {
        let flag = b.ins().load(
            types::I64,
            MemFlagsData::trusted(),
            ctx.exec_ctx,
            ctx.helpers.jit_error_flag_offset as i32,
        );
        let (landing, err) = {
            let st = ctx.pure_try.borrow();
            let stack = st
                .entry_stacks
                .get(header.block.0 as usize)
                .cloned()
                .unwrap_or_default();
            let landing = stack.last().and_then(|h| st.clif_map.get(h).copied());
            (landing, st.err_ret)
        };
        let resume = b.create_block();
        match (landing, err) {
            (Some(t), _) => {
                let rej = b.create_block();
                b.ins().brif(flag, rej, &[], resume, &[]);
                b.switch_to_block(rej);
                let boxed = crate::clif::emit::load_native_result(b, ctx.helpers, ctx.exec_ctx);
                b.declare_value_needs_stack_map(boxed);
                let zero = b.ins().iconst(types::I64, 0);
                b.ins().store(
                    MemFlagsData::trusted(),
                    zero,
                    ctx.exec_ctx,
                    ctx.helpers.jit_error_flag_offset as i32,
                );
                b.ins().jump(t, &[boxed.into()]);
                b.switch_to_block(resume);
            }
            (None, Some(e)) => {
                b.ins().brif(flag, e, &[], resume, &[]);
                b.switch_to_block(resume);
            }
            (None, None) => {}
        }
    }
    let mut args = Vec::new();
    for &p in &ssa.blocks[header.block.0 as usize].params {
        let arg = load_home_value(b, ctx, ssa.reg(p), ssa.value_ty(p))?;
        args.push(BlockArg::from(arg));
    }
    b.ins().jump(header_blk, &args);
    Ok(())
}

pub(super) fn expand_resume(
    ssa: &SsaProto,
    entry_stacks: &[Vec<usize>],
    resume_blk: usize,
    rpo: &mut Vec<usize>,
    rpo_pos: &mut [usize],
    reached: &mut [bool],
) {
    let enclosing = entry_stacks.get(resume_blk).cloned().unwrap_or_default();
    let mut stack: Vec<usize> = enclosing;
    while let Some(b) = stack.pop() {
        if b >= reached.len() || reached[b] {
            continue;
        }
        reached[b] = true;
        rpo_pos[b] = rpo.len();
        rpo.push(b);
        match &ssa.blocks[b].term {
            SsaTerm::Jump { target, .. } => {
                let s = target.0 as usize;
                if s < reached.len() && !reached[s] {
                    stack.push(s);
                }
            }
            SsaTerm::Branch {
                then_blk, else_blk, ..
            } => {
                for s in [then_blk.0 as usize, else_blk.0 as usize] {
                    if s < reached.len() && !reached[s] {
                        stack.push(s);
                    }
                }
            }
            SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => {}
        }
        for inst in &ssa.blocks[b].insts {
            if let Some(landing) = inst.try_landing()
                && let Some(e) = ssa.catch_at(landing.ip as usize)
            {
                let h = e.block.0 as usize;
                if h < reached.len() && !reached[h] {
                    stack.push(h);
                }
            }
        }
    }
}
