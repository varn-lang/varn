use std::collections::{BTreeMap, BTreeSet};

use vn_types::mir::{FlowGraph, MirBlock, MirEntryKind, MirInst, MirOp, MirProto, MirValue};
use vn_types::ssa::{BlockId, SsaTerm, ValueId};

use super::versioning::VersionPlan;

struct Loop {
    body: BTreeSet<usize>,
    live_out: Vec<ValueId>,
    exit: Option<usize>,
}

struct Join {
    block: BlockId,
    live: Vec<ValueId>,
}

pub(super) fn version_loops(mir: &mut MirProto, plans: &[VersionPlan]) {
    for plan in plans {
        let graph = FlowGraph::of(mir);
        if let Some(found) = inspect(mir, &graph, plan.header) {
            apply(mir, plan, &found);
        }
    }
}

fn inspect(mir: &MirProto, graph: &FlowGraph, header: usize) -> Option<Loop> {
    let body: BTreeSet<usize> = graph.loop_body(header).into_iter().collect();
    if body.is_empty() {
        return None;
    }
    let defined: BTreeSet<ValueId> = body
        .iter()
        .flat_map(|&block| definitions(&mir.blocks[block]))
        .collect();
    let mut used_outside = BTreeSet::new();
    for (index, block) in mir.blocks.iter().enumerate() {
        if !body.contains(&index) {
            for_each_use(block, |value| {
                used_outside.insert(value);
            });
        }
    }
    let live_at_entries = mir
        .secondary_entries
        .iter()
        .filter(|entry| !body.contains(&(entry.block.0 as usize)))
        .flat_map(|entry| entry.live.iter().copied());
    used_outside.extend(live_at_entries);
    let live_out: Vec<ValueId> = defined.intersection(&used_outside).copied().collect();
    let exits: BTreeSet<usize> = body
        .iter()
        .flat_map(|&block| targets(&mir.blocks[block].term))
        .filter(|target| !body.contains(target))
        .collect();
    let exit = if live_out.is_empty() {
        None
    } else if exits.len() == 1 {
        exits.first().copied()
    } else {
        return None;
    };
    Some(Loop {
        body,
        live_out,
        exit,
    })
}

fn apply(mir: &mut MirProto, plan: &VersionPlan, found: &Loop) {
    let mut values: BTreeMap<ValueId, ValueId> = BTreeMap::new();
    let mut blocks: BTreeMap<usize, BlockId> = BTreeMap::new();
    for (offset, &block) in found.body.iter().enumerate() {
        blocks.insert(block, BlockId((mir.blocks.len() + offset) as u32));
        for value in definitions(&mir.blocks[block]).collect::<Vec<_>>() {
            let copy = duplicate(mir, value);
            values.insert(value, copy);
        }
    }
    copy_facts(mir, &values);
    let elide: BTreeSet<ValueId> = plan.elide.iter().copied().collect();
    for &block in &found.body {
        let copy = clone_block(&mir.blocks[block], &values, &blocks, &elide);
        mir.blocks.push(copy);
    }
    if let Some(exit) = found.exit {
        let join = join_block(mir, found, exit);
        for &block in &found.body {
            retarget(&mut mir.blocks[block].term, exit, &join, |value| value);
            let copy = blocks[&block].0 as usize;
            retarget(&mut mir.blocks[copy].term, exit, &join, |value| {
                values.get(&value).copied().unwrap_or(value)
            });
        }
        rename_outside(mir, found, &blocks, &join);
    }
    guard(mir, plan, &blocks);
}

fn duplicate(mir: &mut MirProto, value: ValueId) -> ValueId {
    let ty = mir.values[value.0 as usize].ty;
    let reg = mir.reg(value);
    fresh(mir, ty, reg)
}

fn copy_facts(mir: &mut MirProto, values: &BTreeMap<ValueId, ValueId>) {
    for list in [
        &mut mir.facts.no_overflow,
        &mut mir.facts.in_range,
        &mut mir.facts.certain_casts,
    ] {
        let copies: Vec<ValueId> = list
            .iter()
            .filter_map(|value| values.get(value).copied())
            .collect();
        list.extend(copies);
        list.sort_unstable_by_key(|value| value.0);
    }
}

fn clone_block(
    block: &MirBlock,
    values: &BTreeMap<ValueId, ValueId>,
    blocks: &BTreeMap<usize, BlockId>,
    elide: &BTreeSet<ValueId>,
) -> MirBlock {
    let renamed = |value: &mut ValueId| {
        if let Some(copy) = values.get(value) {
            *value = *copy;
        }
    };
    let mut copy = block.clone();
    copy.params.iter_mut().for_each(renamed);
    for inst in &mut copy.insts {
        if let MirOp::ElementLoad { index, checked, .. }
        | MirOp::ElementStore { index, checked, .. } = &mut inst.op
        {
            *checked = !elide.contains(index);
        }
        inst.op.for_each_use_mut(renamed);
        if let Some(dest) = &mut inst.dest {
            renamed(dest);
        }
    }
    copy.term.for_each_use_mut(renamed);
    let moved = |target: &mut BlockId| {
        if let Some(clone) = blocks.get(&(target.0 as usize)) {
            *target = *clone;
        }
    };
    match &mut copy.term {
        SsaTerm::Jump { target, .. } => moved(target),
        SsaTerm::Branch {
            then_blk, else_blk, ..
        } => {
            moved(then_blk);
            moved(else_blk);
        }
        SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => {}
    }
    copy
}

fn join_block(mir: &mut MirProto, found: &Loop, exit: usize) -> Join {
    let block = BlockId(mir.blocks.len() as u32);
    let live: Vec<ValueId> = found
        .live_out
        .iter()
        .map(|&value| duplicate(mir, value))
        .collect();
    let forwarded: Vec<ValueId> = mir.blocks[exit]
        .params
        .clone()
        .into_iter()
        .map(|value| duplicate(mir, value))
        .collect();
    let mut params = live.clone();
    params.extend(forwarded.iter().copied());
    mir.blocks.push(MirBlock {
        cold: false,
        params,
        insts: Vec::new(),
        term: SsaTerm::Jump {
            target: BlockId(exit as u32),
            args: forwarded,
        },
    });
    Join {
        block,
        live: found.live_out.clone(),
    }
}

fn retarget(term: &mut SsaTerm, exit: usize, join: &Join, version: impl Fn(ValueId) -> ValueId) {
    let edge = |target: &mut BlockId, args: &mut Vec<ValueId>| {
        if target.0 as usize == exit {
            let mut through: Vec<ValueId> = join.live.iter().map(|&value| version(value)).collect();
            through.append(args);
            *args = through;
            *target = join.block;
        }
    };
    match term {
        SsaTerm::Jump { target, args } => edge(target, args),
        SsaTerm::Branch {
            then_blk,
            then_args,
            else_blk,
            else_args,
            ..
        } => {
            edge(then_blk, then_args);
            edge(else_blk, else_args);
        }
        SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => {}
    }
}

fn rename_outside(
    mir: &mut MirProto,
    found: &Loop,
    clones: &BTreeMap<usize, BlockId>,
    join: &Join,
) {
    let joined: BTreeMap<ValueId, ValueId> = join
        .live
        .iter()
        .copied()
        .zip(mir.blocks[join.block.0 as usize].params.iter().copied())
        .collect();
    let renamed = |value: &mut ValueId| {
        if let Some(through) = joined.get(value) {
            *value = *through;
        }
    };
    let copies: BTreeSet<usize> = clones.values().map(|block| block.0 as usize).collect();
    for (index, block) in mir.blocks.iter_mut().enumerate() {
        if found.body.contains(&index) || copies.contains(&index) {
            continue;
        }
        for inst in &mut block.insts {
            inst.op.for_each_use_mut(renamed);
            if let Some(resume) = &mut inst.resume {
                resume.live.iter_mut().for_each(renamed);
            }
        }
        block.term.for_each_use_mut(renamed);
    }
    for entry in &mut mir.secondary_entries {
        if !found.body.contains(&(entry.block.0 as usize)) {
            entry.live.iter_mut().for_each(renamed);
        }
    }
}

fn guard(mir: &mut MirProto, plan: &VersionPlan, clones: &BTreeMap<usize, BlockId>) {
    let guard = BlockId(mir.blocks.len() as u32);
    let header = BlockId(plan.header as u32);
    let SsaTerm::Jump { args, .. } = mir.blocks[plan.preheader].term.clone() else {
        return;
    };
    let (line, ip) = mir.blocks[plan.preheader]
        .insts
        .last()
        .map_or((0, 0), |inst| (inst.line, inst.ip));
    let params: Vec<ValueId> = mir.blocks[plan.header]
        .params
        .clone()
        .into_iter()
        .map(|value| duplicate(mir, value))
        .collect();
    let reg = params.first().map_or(0, |&param| mir.reg(param));
    let covered = fresh(mir, vn_types::mir::MirTy::Bool, reg);
    mir.blocks.push(MirBlock {
        cold: false,
        params: params.clone(),
        insts: vec![MirInst {
            dest: Some(covered),
            op: MirOp::Covers {
                guards: plan.guards.clone(),
            },
            line,
            ip,
            cache: None,
            resume: None,
        }],
        term: SsaTerm::Branch {
            cond: covered,
            then_blk: clones[&plan.header],
            then_args: params.clone(),
            else_blk: header,
            else_args: params,
        },
    });
    mir.blocks[plan.preheader].term = SsaTerm::Jump {
        target: guard,
        args,
    };
    for entry in &mut mir.secondary_entries {
        if entry.block == header && matches!(entry.kind, MirEntryKind::Loop { .. }) {
            entry.block = guard;
        }
    }
}

fn fresh(mir: &mut MirProto, ty: vn_types::mir::MirTy, reg: u32) -> ValueId {
    let value = ValueId(mir.values.len() as u32);
    mir.values.push(MirValue { ty });
    mir.regs.resize(value.0 as usize, reg);
    mir.regs.push(reg);
    value
}

fn definitions(block: &MirBlock) -> impl Iterator<Item = ValueId> + '_ {
    block
        .params
        .iter()
        .copied()
        .chain(block.insts.iter().filter_map(MirInst::def))
}

fn for_each_use(block: &MirBlock, mut visit: impl FnMut(ValueId)) {
    for inst in &block.insts {
        inst.op.for_each_use(&mut visit);
        if let Some(resume) = &inst.resume {
            resume.live.iter().copied().for_each(&mut visit);
        }
    }
    block.term.for_each_use(&mut visit);
}

fn targets(term: &SsaTerm) -> Vec<usize> {
    match term {
        SsaTerm::Jump { target, .. } => vec![target.0 as usize],
        SsaTerm::Branch {
            then_blk, else_blk, ..
        } => vec![then_blk.0 as usize, else_blk.0 as usize],
        SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => Vec::new(),
    }
}
