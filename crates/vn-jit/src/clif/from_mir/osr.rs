use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{types, Block, BlockArg, InstBuilder, MemFlagsData, TrapCode, Value};
use cranelift_frontend::{FunctionBuilder, Variable};
use vn_types::mir::{
    CompileKind, FlowGraph, MirEntryKind, MirInst, MirOp, MirProto, MirSecondaryEntry,
};
use vn_types::ssa::SsaOp;

use super::entry_plan::Exits;
use super::store::{clif_ty, define, is_heap, land, load_home_value};
use super::Ctx;
use vn_types::ssa::ValueId;

pub(super) fn emit_exit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    exit: &MirSecondaryEntry,
    blk: Block,
) -> Result<(), String> {
    b.switch_to_block(blk);
    super::store::drop_home_addrs(ctx);
    let params: Vec<Value> = b.block_params(blk).to_vec();
    match exit.kind {
        MirEntryKind::Catch => {
            let error = super::exceptions::landing_error(ctx, exit.block.0 as usize)?;
            let &[thrown] = params.as_slice() else {
                return Err("from_mir: a landing takes only its error".into());
            };
            b.declare_value_needs_stack_map(thrown);
            super::store::home_store(b, ctx, ctx.mir.reg(error), thrown)?;
        }
        MirEntryKind::LoopExit => {
            let declared = &ctx.mir.blocks[exit.block.0 as usize].params;
            for (&p, &value) in declared.iter().zip(&params) {
                define(b, ctx, values, p, value);
            }
            let live: Vec<ValueId> = declared.iter().chain(&exit.live).copied().collect();
            for &v in &live {
                super::load_value(b, ctx, values, v)?;
            }
            super::extra::spill(b, ctx, values, &live)?;
        }
        MirEntryKind::Loop { .. } | MirEntryKind::Resume => {
            return Err(format!("from_mir: {:?} is not a region exit", exit.kind));
        }
    }
    super::exceptions::hand_over_handlers(b, ctx, exit.block.0 as usize)?;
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
    mir: &MirProto,
    entries: &[&MirSecondaryEntry],
    exits: &Exits<'_>,
    carried: &mut FxHashMap<ValueId, Variable>,
) {
    let live: std::collections::BTreeSet<ValueId> = entries
        .iter()
        .chain(exits.values())
        .flat_map(|e| e.live.iter().copied())
        .collect();
    let hoisted = entries.first().map(|_| mir.hoisted.iter().copied());
    for v in live.into_iter().chain(hoisted.into_iter().flatten()) {
        declare(b, mir, v, carried);
    }
}

fn declare(
    b: &mut FunctionBuilder,
    mir: &MirProto,
    v: ValueId,
    carried: &mut FxHashMap<ValueId, Variable>,
) {
    let kind = mir.value_ty(v);
    if let Some(ty) = clif_ty(kind) {
        carried.entry(v).or_insert_with(|| {
            let var = b.declare_var(ty);
            if is_heap(kind) {
                b.declare_var_needs_stack_map(var);
            }
            var
        });
    }
}

pub(super) fn create_entrances(
    b: &mut FunctionBuilder,
    mir: &MirProto,
    entries: &[&MirSecondaryEntry],
) -> BTreeMap<usize, Block> {
    entries
        .iter()
        .filter(|entry| matches!(entry.kind, MirEntryKind::Loop { .. }))
        .map(|entry| {
            let at = entry.block.0 as usize;
            let entrance = b.create_block();
            for &p in &mir.blocks[at].params {
                let ty = clif_ty(mir.value_ty(p)).expect("header param created");
                b.append_block_param(entrance, ty);
            }
            (at, entrance)
        })
        .collect()
}

pub(super) fn emit_entrances(b: &mut FunctionBuilder, view: &super::context::View<'_>) {
    for (&at, &entrance) in view.entrances {
        b.switch_to_block(entrance);
        let args: Vec<BlockArg> = b
            .block_params(entrance)
            .iter()
            .map(|&p| BlockArg::from(p))
            .collect();
        b.ins().jump(view.blocks[at].expect("block created"), &args);
    }
}

pub(super) fn emit_stubs(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    kind: CompileKind,
    entries: &[&MirSecondaryEntry],
    view: &super::context::View<'_>,
) -> Result<(), String> {
    if entries.is_empty() {
        return Ok(());
    }
    let stubs = if matches!(kind, CompileKind::Loops(_)) {
        emit_dispatch(b, ctx, entries)
    } else {
        let stub = b.create_block();
        b.ins().jump(stub, &[]);
        vec![stub]
    };
    for (entry, stub) in entries.iter().zip(stubs) {
        b.switch_to_block(stub);
        let into = view.target(entry.block, false)?;
        emit_entry(b, ctx, values, entry, into)?;
    }
    Ok(())
}

fn emit_dispatch(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    entries: &[&MirSecondaryEntry],
) -> Vec<Block> {
    let requested = b.ins().load(
        types::I64,
        MemFlagsData::trusted(),
        ctx.exec_ctx,
        ctx.helpers.jit_osr_ip_offset as i32,
    );
    let stubs: Vec<Block> = entries.iter().map(|_| b.create_block()).collect();
    for (entry, &stub) in entries.iter().zip(&stubs) {
        let next = b.create_block();
        let hit = b
            .ins()
            .icmp_imm_u(IntCC::Equal, requested, i64::from(entry.ip));
        b.ins().brif(hit, stub, &[], next, &[]);
        b.switch_to_block(next);
    }
    b.ins().trap(TrapCode::user(1).expect("non-zero trap code"));
    stubs
}

fn emit_entry(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    header: &MirSecondaryEntry,
    header_blk: Block,
) -> Result<(), String> {
    let mir = ctx.mir;
    let consts: FxHashMap<ValueId, &MirInst> = mir
        .blocks
        .iter()
        .flat_map(|blk| blk.insts.iter())
        .filter(|inst| {
            matches!(
                inst.op.source(),
                Some(SsaOp::ConstInt(_) | SsaOp::ConstFloat(_) | SsaOp::ConstBool(_))
            )
        })
        .filter_map(|inst| Some((inst.def()?, inst)))
        .collect();
    super::store::drop_home_addrs(ctx);
    for &v in &header.live {
        if let Some(inst) = consts.get(&v) {
            if let Some(out) = super::scalar::emit_inst(b, ctx, values, inst)? {
                land(b, ctx, values, Some(v), out)?;
            }
            continue;
        }
        let x = load_home_value(b, ctx, mir.reg(v), mir.value_ty(v))?;
        define(b, ctx, values, v, x);
    }
    if header.kind == MirEntryKind::Resume {
        check_resume_error(b, ctx, header);
    }
    let block = header.block.0 as usize;
    rematerialize(b, ctx, values, block)?;
    let mut args = Vec::new();
    for &p in &mir.blocks[block].params {
        let arg = load_home_value(b, ctx, mir.reg(p), mir.value_ty(p))?;
        args.push(BlockArg::from(arg));
    }
    b.ins().jump(header_blk, &args);
    Ok(())
}

fn rematerialize(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    entry: usize,
) -> Result<(), String> {
    let mir = ctx.mir;
    let mut read: Vec<&MirInst> = Vec::new();
    for &block in FlowGraph::of(mir).rpo.iter().rev() {
        if block == entry || !super::cfg::dominates(mir, block, entry) {
            continue;
        }
        for inst in mir.blocks[block].insts.iter().rev() {
            let Some(dest) = inst.def() else {
                continue;
            };
            if !matches!(inst.op, MirOp::ArrayView { .. }) && !mir.hoisted.contains(&dest) {
                continue;
            }
            let mut wanted = super::cfg::read_after(mir, entry, dest, block);
            for later in &read {
                later.for_each_use(|v| wanted |= v == dest);
            }
            if wanted {
                read.push(inst);
            }
        }
    }
    for inst in read.into_iter().rev() {
        if let Some(out) = super::scalar::emit_inst(b, ctx, values, inst)? {
            land(b, ctx, values, inst.def(), out)?;
        }
    }
    Ok(())
}

fn check_resume_error(b: &mut FunctionBuilder, ctx: &Ctx<'_>, header: &MirSecondaryEntry) {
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
