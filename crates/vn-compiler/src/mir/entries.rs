use std::collections::BTreeSet;

use crate::ssa::ir::{SsaFunc, Terminator};
use vn_types::mir::{MirEntryKind, MirSecondaryEntry};
use vn_types::ssa::SsaOp;
use vn_types::ssa::{BlockId, ValueId};

use super::Emitted;

pub(super) fn secondary_entries(ssa: &SsaFunc, emitted: &Emitted<'_>) -> Vec<MirSecondaryEntry> {
    let bodies = loop_bodies(ssa, emitted);
    let mut out = loop_entries(emitted, &bodies);
    out.extend(loop_exit_entries(ssa, emitted, &bodies));
    out.extend(resume_entries(ssa, emitted));
    out.extend(catch_entries(ssa, emitted));
    out.sort_by_key(|e| (e.ip, e.block));
    out
}

fn block_ip(emitted: &Emitted<'_>, b: usize) -> Option<u32> {
    let off = emitted.block_offset.get(b).copied().unwrap_or(usize::MAX);
    if off == usize::MAX {
        return None;
    }
    u32::try_from(off).ok()
}

fn loop_entries(emitted: &Emitted<'_>, bodies: &[LoopBody]) -> Vec<MirSecondaryEntry> {
    let headers: BTreeSet<usize> = bodies.iter().map(|body| body.header).collect();
    headers
        .into_iter()
        .filter_map(|b| {
            let ip = block_ip(emitted, b)?;
            let outermost = bodies
                .iter()
                .filter(|body| body.inside[b])
                .max_by_key(|body| body.inside.iter().filter(|held| **held).count())?;
            let nest = block_ip(emitted, outermost.header)?;
            let mut live: Vec<ValueId> = emitted.liveness.live_in[b]
                .iter()
                .copied()
                .map(ValueId)
                .collect();
            live.sort_unstable();
            Some(MirSecondaryEntry {
                block: BlockId(b as u32),
                ip,
                live,
                kind: MirEntryKind::Loop { nest },
            })
        })
        .collect()
}

struct LoopBody {
    header: usize,
    inside: Vec<bool>,
}

fn loop_bodies(ssa: &SsaFunc, emitted: &Emitted<'_>) -> Vec<LoopBody> {
    let off = |b: usize| emitted.block_offset.get(b).copied().unwrap_or(usize::MAX);
    let mut preds = vec![Vec::new(); ssa.blocks.len()];
    for (b, block) in ssa.blocks.iter().enumerate() {
        let handlers = block.insts.iter().filter_map(|inst| {
            if let SsaOp::Try { handler } = &inst.kind {
                Some(handler.0 as usize)
            } else {
                None
            }
        });
        for target in successors(&block.term).into_iter().chain(handlers) {
            preds[target].push(b);
        }
    }
    let mut bodies = Vec::new();
    for (latch, block) in ssa.blocks.iter().enumerate() {
        for header in successors(&block.term) {
            if off(latch) == usize::MAX || off(header) > off(latch) {
                continue;
            }
            let mut inside = vec![false; ssa.blocks.len()];
            inside[header] = true;
            let mut stack = vec![latch];
            while let Some(b) = stack.pop() {
                if !std::mem::replace(&mut inside[b], true) {
                    stack.extend(preds[b].iter().copied());
                }
            }
            let entry = ssa.entry.0 as usize;
            if header == entry || !inside[entry] {
                bodies.push(LoopBody { header, inside });
            }
        }
    }
    bodies
}

fn successors(term: &Terminator) -> Vec<usize> {
    match term {
        Terminator::Jump { target, .. } => vec![target.0 as usize],
        Terminator::Branch {
            then_blk, else_blk, ..
        } => vec![then_blk.0 as usize, else_blk.0 as usize],
        Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => Vec::new(),
    }
}

fn loop_exit_entries(
    ssa: &SsaFunc,
    emitted: &Emitted<'_>,
    bodies: &[LoopBody],
) -> Vec<MirSecondaryEntry> {
    let mut is_exit = vec![false; ssa.blocks.len()];
    for body in bodies {
        for (b, block) in ssa.blocks.iter().enumerate() {
            if !body.inside[b] {
                continue;
            }
            for target in successors(&block.term) {
                is_exit[target] |= !body.inside[target];
            }
        }
    }
    is_exit
        .iter()
        .enumerate()
        .filter(|(_, exit)| **exit)
        .filter_map(|(b, _)| {
            let ip = block_ip(emitted, b)?;
            let mut live: Vec<ValueId> = emitted.liveness.live_in[b]
                .iter()
                .copied()
                .map(ValueId)
                .collect();
            live.sort_unstable();
            Some(MirSecondaryEntry {
                block: BlockId(b as u32),
                ip,
                live,
                kind: MirEntryKind::LoopExit,
            })
        })
        .collect()
}

fn resume_entries(ssa: &SsaFunc, emitted: &Emitted<'_>) -> Vec<MirSecondaryEntry> {
    let mut out = Vec::new();
    for (b, block) in ssa.blocks.iter().enumerate() {
        let cont = match &block.term {
            Terminator::Jump { target, .. } => target.0,
            Terminator::Branch { .. } => continue,
            Terminator::Return(_) => continue,
            Terminator::Throw(_) => continue,
            Terminator::Unreachable => continue,
        };
        for (i, inst) in block.insts.iter().enumerate() {
            if !matches!(&inst.kind, SsaOp::Await { .. }) {
                continue;
            }
            let Some(next) = emitted.inst_next.get(b).and_then(|row| row.get(i)).copied() else {
                continue;
            };
            if next == usize::MAX {
                continue;
            }
            let Ok(ip) = u32::try_from(next) else {
                continue;
            };
            if ip == u32::MAX {
                continue;
            }
            let live: Vec<ValueId> = emitted
                .liveness
                .live_after(ssa, b, i)
                .into_iter()
                .map(|v| ValueId(v.0))
                .collect();
            out.push(MirSecondaryEntry {
                block: BlockId(cont),
                ip,
                live,
                kind: MirEntryKind::Resume,
            });
        }
    }
    out
}

fn catch_entries(ssa: &SsaFunc, emitted: &Emitted<'_>) -> Vec<MirSecondaryEntry> {
    let mut out = Vec::new();
    for block in &ssa.blocks {
        for inst in &block.insts {
            let SsaOp::Try { handler } = &inst.kind else {
                continue;
            };
            let h = handler.0 as usize;
            if h >= ssa.blocks.len() {
                continue;
            }
            let Some(ip) = block_ip(emitted, h) else {
                continue;
            };
            let dest = inst.dest.map(|v| v.0);
            let mut live: Vec<ValueId> = emitted.liveness.live_in[h]
                .iter()
                .copied()
                .filter(|v| Some(*v) != dest)
                .map(ValueId)
                .collect();
            live.sort_unstable();
            out.push(MirSecondaryEntry {
                block: BlockId(h as u32),
                ip,
                live,
                kind: MirEntryKind::Catch,
            });
        }
    }
    out
}
