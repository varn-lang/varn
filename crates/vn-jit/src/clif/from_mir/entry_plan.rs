use std::collections::BTreeMap;

use vn_types::mir::{CompileKind, MirEntryKind, MirProto, MirSecondaryEntry};
use vn_types::ssa::{BlockId, SsaOp, SsaTerm};

use super::setup::Reach;

pub(super) struct EntryPlan<'s> {
    pub entries: Vec<&'s MirSecondaryEntry>,
    pub exits: Exits<'s>,
    pub emitting: Vec<bool>,
    pub order: Vec<usize>,
}

pub(super) fn build<'s>(
    mir: &'s MirProto,
    kind: CompileKind,
    reach: &Reach,
) -> Result<EntryPlan<'s>, String> {
    let entries = entries(mir, kind, &reach.reached)?;
    let exits = region_exits(mir, &entries, reach);
    let emitting = if entries.is_empty() {
        reach.reached.clone()
    } else {
        let roots: Vec<usize> = entries
            .iter()
            .flat_map(|e| {
                let block = e.block.0 as usize;
                std::iter::once(block).chain(reach.full_entry_stacks[block].iter().copied())
            })
            .collect();
        super::cfg::closure_of(mir, &roots, |b| exits.contains_key(&b))
    };
    let order = reach.rpo.iter().copied().filter(|&i| emitting[i]).collect();
    Ok(EntryPlan {
        entries,
        exits,
        emitting,
        order,
    })
}

pub(super) type Exits<'s> = BTreeMap<usize, &'s MirSecondaryEntry>;

fn region_exits<'s>(
    mir: &'s MirProto,
    entries: &[&MirSecondaryEntry],
    reach: &super::setup::Reach,
) -> Exits<'s> {
    let whole_rest = Exits::new();
    if entries
        .iter()
        .any(|e| !matches!(e.kind, MirEntryKind::Loop { .. }))
    {
        return whole_rest;
    }
    let loops: Vec<_> = reach
        .rpo
        .iter()
        .map(|&header| {
            vn_types::mir::loop_body(&reach.preds, &reach.rpo_pos, &reach.reached, header)
        })
        .collect();
    let mut region = rustc_hash::FxHashSet::default();
    for entry in entries {
        let start = entry.block.0 as usize;
        let enclosing = |block: usize| {
            loops
                .iter()
                .filter(|body| body.contains(&block))
                .max_by_key(|body| body.len())
        };
        if let Some(body) = enclosing(start) {
            region.extend(body.iter().copied());
            continue;
        }
        let versions = super::cfg::normal_succs(mir, start);
        if versions.is_empty() {
            return whole_rest;
        }
        region.insert(start);
        for version in versions {
            let Some(body) = enclosing(version) else {
                return whole_rest;
            };
            region.extend(body.iter().copied());
        }
    }
    let mut exits = Exits::new();
    for (b, blk) in mir.blocks.iter().enumerate() {
        if !region.contains(&b) {
            continue;
        }
        let opened = blk
            .insts
            .iter()
            .filter_map(|inst| mir.catch_at(inst.try_landing()?.ip as usize));
        let enclosing = reach.full_entry_stacks[b]
            .iter()
            .filter_map(|&handler| mir.catch_of(BlockId(handler as u32)));
        for catch in opened.chain(enclosing) {
            let handler = catch.block.0 as usize;
            if !region.contains(&handler) {
                exits.insert(handler, catch);
            }
        }
        for successor in super::cfg::normal_succs(mir, b) {
            let target = through_joins(mir, successor);
            if region.contains(&target) {
                continue;
            }
            match mir.loop_exit(BlockId(target as u32)) {
                Some(exit) => exits.insert(target, exit),
                None => return whole_rest,
            };
        }
    }
    exits
}

fn through_joins(mir: &MirProto, mut block: usize) -> usize {
    while mir.loop_exit(BlockId(block as u32)).is_none() && only_writes_back(mir, block) {
        let SsaTerm::Jump { target, .. } = &mir.blocks[block].term else {
            break;
        };
        block = target.0 as usize;
    }
    block
}

fn only_writes_back(mir: &MirProto, block: usize) -> bool {
    mir.blocks[block]
        .insts
        .iter()
        .all(|inst| matches!(inst.op.source(), Some(SsaOp::SetFixedField { .. })))
}

fn entries<'s>(
    mir: &'s MirProto,
    kind: CompileKind,
    reached: &[bool],
) -> Result<Vec<&'s MirSecondaryEntry>, String> {
    let found: Vec<&MirSecondaryEntry> = match kind {
        CompileKind::Call => return Ok(Vec::new()),
        CompileKind::Resume(ip) => mir
            .secondary_entries
            .iter()
            .filter(|e| e.kind == MirEntryKind::Resume && e.ip as usize == ip)
            .take(1)
            .collect(),
        CompileKind::Loops(nest) => {
            let mut seen = std::collections::BTreeSet::new();
            mir.secondary_entries
                .iter()
                .filter(|e| {
                    let block = e.block.0 as usize;
                    e.kind == MirEntryKind::Loop { nest } && reached[block] && seen.insert(e.ip)
                })
                .collect()
        }
    };
    if found.is_empty() {
        return Err(format!("from_mir: no secondary entry for {kind:?}"));
    }
    Ok(found)
}
