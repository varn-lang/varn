use std::collections::BTreeSet;

use super::{inst, new_value};
use crate::ssa::ir::{BlockId, SsaFunc, Terminator, Value};
use crate::ssa::liveness::Liveness;
use vn_tir::BackendTy;
use vn_types::ssa::{generator_slot, SsaBinOp, SsaOp};

pub(super) struct SuspendPoint {
    block: usize,
    index: usize,
    handlers: Vec<BlockId>,
}

pub(super) fn suspend_points(func: &SsaFunc) -> Result<Vec<SuspendPoint>, crate::OptError> {
    let mut entry: Vec<Option<Vec<BlockId>>> = vec![None; func.blocks.len()];
    let mut work = vec![(func.entry, Vec::new())];
    let mut points = Vec::new();
    while let Some((block, mut handlers)) = work.pop() {
        let b = block.0 as usize;
        if let Some(seen) = &entry[b] {
            if *seen != handlers {
                return Err(crate::OptError::Internal(
                    "generator: a block is reached under two handler stacks".to_owned(),
                ));
            }
            continue;
        }
        entry[b] = Some(handlers.clone());
        for (index, inst) in func.blocks[b].insts.iter().enumerate() {
            if let SsaOp::Try { handler } = &inst.kind {
                work.push((*handler, handlers.clone()));
                handlers.push(*handler);
            } else if matches!(inst.kind, SsaOp::PopTry) {
                handlers.pop();
            } else if matches!(inst.kind, SsaOp::Yield { .. }) {
                points.push(SuspendPoint {
                    block: b,
                    index,
                    handlers: handlers.clone(),
                });
            }
        }
        for (target, _) in crate::ssa::verify::out_edges(&func.blocks[b].term) {
            work.push((target, handlers.clone()));
        }
    }
    points.sort_by_key(|p| (p.block, p.index));
    Ok(points)
}

pub(super) fn values_live_across(func: &SsaFunc, points: &[SuspendPoint]) -> BTreeSet<Value> {
    let liveness = Liveness::analyze(func);
    let mut out = BTreeSet::new();
    for point in points {
        let resumed = func.blocks[point.block].insts[point.index].dest;
        out.extend(
            liveness
                .live_after(func, point.block, point.index)
                .into_iter()
                .filter(|v| Some(*v) != resumed),
        );
    }
    out
}

pub(super) fn cut_at_yields(
    func: &mut SsaFunc,
    points: &[SuspendPoint],
    frame: Value,
    keeps_homes: bool,
) -> Vec<BlockId> {
    let mut resumes = vec![BlockId(0); points.len()];
    for (k, point) in points.iter().enumerate().rev() {
        let resume = func.alloc_block();
        resumes[k] = resume;

        let number = new_value(func, BackendTy::INT);
        let source = &mut func.blocks[point.block];
        let suffix = source.insts.split_off(point.index + 1);
        let Some(yielded) = source.insts.pop() else {
            continue;
        };
        let (line, scope) = (yielded.line, yielded.scope);
        let SsaOp::Yield { operand } = yielded.kind else {
            continue;
        };
        if keeps_homes {
            source.insts.push(inst(None, SsaOp::GenSave, line, scope));
        }
        source.insts.push(inst(
            Some(number),
            SsaOp::ConstInt(k as i64 + 1),
            line,
            scope,
        ));
        source.insts.push(inst(
            None,
            SsaOp::GenStore {
                frame,
                slot: generator_slot::NEXT,
                value: number,
            },
            line,
            scope,
        ));
        for _ in &point.handlers {
            source.insts.push(inst(None, SsaOp::PopTry, line, scope));
        }
        let term = std::mem::replace(&mut source.term, Terminator::Return(Some(operand)));
        let (term_line, term_scope) = (source.term_line, source.term_scope);
        source.term_line = line;
        source.term_scope = scope;

        let landing = func.block_mut(resume);
        if keeps_homes {
            landing
                .insts
                .push(inst(None, SsaOp::GenRestore, line, scope));
        }
        landing.insts.push(inst(
            yielded.dest,
            SsaOp::GenLoad {
                frame,
                slot: generator_slot::CLOSING,
            },
            line,
            scope,
        ));
        for &handler in &point.handlers {
            landing
                .insts
                .push(inst(None, SsaOp::Try { handler }, line, scope));
        }
        landing.insts.extend(suffix);
        landing.term = term;
        landing.term_line = term_line;
        landing.term_scope = term_scope;
    }
    resumes
}

pub(super) fn detach_entry(func: &mut SsaFunc) -> BlockId {
    let body = func.alloc_block();
    let entry = func.entry;
    let source = func.block_mut(entry);
    let insts = std::mem::take(&mut source.insts);
    let term = std::mem::replace(&mut source.term, Terminator::Unreachable);
    let (line, scope) = (source.term_line, source.term_scope);
    source.term_line = 0;
    source.term_scope = 0;
    let target = func.block_mut(body);
    target.insts = insts;
    target.term = term;
    target.term_line = line;
    target.term_scope = scope;
    body
}

pub(super) fn dispatch(func: &mut SsaFunc, frame: Value, body: BlockId, resumes: &[BlockId]) {
    let entry = func.entry;
    func.block_mut(entry)
        .insts
        .push(inst(Some(frame), SsaOp::GenFrame, 0, 0));
    let Some((&last, earlier)) = resumes.split_last() else {
        jump(func, entry, body);
        return;
    };
    let point = new_value(func, BackendTy::INT);
    func.block_mut(entry).insts.push(inst(
        Some(point),
        SsaOp::GenLoad {
            frame,
            slot: generator_slot::NEXT,
        },
        0,
        0,
    ));
    let started = new_value(func, BackendTy::INT);
    let block = func.block_mut(entry);
    block
        .insts
        .push(inst(Some(started), SsaOp::ConstInt(0), 0, 0));
    block.insts.push(inst(
        None,
        SsaOp::GenStore {
            frame,
            slot: generator_slot::NEXT,
            value: started,
        },
        0,
        0,
    ));
    let targets = std::iter::once(body).chain(earlier.iter().copied());
    let mut at = entry;
    let count = earlier.len() + 1;
    for (number, target) in targets.enumerate() {
        let next = if number + 1 == count {
            last
        } else {
            func.alloc_block()
        };
        let expected = new_value(func, BackendTy::INT);
        let matches = new_value(func, BackendTy::Bool);
        let block = func.block_mut(at);
        block
            .insts
            .push(inst(Some(expected), SsaOp::ConstInt(number as i64), 0, 0));
        block.insts.push(inst(
            Some(matches),
            SsaOp::Binary {
                op: SsaBinOp::IntEq,
                lhs: point,
                rhs: expected,
            },
            0,
            0,
        ));
        block.term = Terminator::Branch {
            cond: matches,
            then_blk: target,
            then_args: Vec::new(),
            else_blk: next,
            else_args: Vec::new(),
        };
        at = next;
    }
}

fn jump(func: &mut SsaFunc, from: BlockId, to: BlockId) {
    func.block_mut(from).term = Terminator::Jump {
        target: to,
        args: Vec::new(),
    };
}
