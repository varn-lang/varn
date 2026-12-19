use super::ir::{Block, BlockId, SsaFunc, Terminator};
use vn_types::ssa::SsaOp;

const UNREACHED: u32 = u32::MAX;

pub(crate) struct DomTree {
    tin: Vec<u32>,
    tout: Vec<u32>,
}

pub(crate) fn block_successors(block: &Block) -> Vec<BlockId> {
    let mut succs = match &block.term {
        Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => Vec::new(),
        Terminator::Jump { target, .. } => vec![*target],
        Terminator::Branch {
            then_blk, else_blk, ..
        } => vec![*then_blk, *else_blk],
    };
    for inst in &block.insts {
        if let SsaOp::Try { handler } = &inst.kind {
            succs.push(*handler);
        }
    }
    succs
}

fn successor_table(func: &SsaFunc) -> Vec<Vec<usize>> {
    func.blocks
        .iter()
        .map(|block| {
            block_successors(block)
                .into_iter()
                .map(|b| b.0 as usize)
                .collect()
        })
        .collect()
}

fn order(succs: &[Vec<usize>], entry: usize) -> Vec<usize> {
    let mut visited = vec![false; succs.len()];
    let mut post = Vec::with_capacity(succs.len());
    let mut stack = vec![(entry, 0)];
    visited[entry] = true;
    while let Some((block, next)) = stack.pop() {
        if let Some(&succ) = succs[block].get(next) {
            stack.push((block, next + 1));
            if !visited[succ] {
                visited[succ] = true;
                stack.push((succ, 0));
            }
        } else {
            post.push(block);
        }
    }
    post.reverse();
    post
}

fn intersect(
    idom: &[Option<usize>],
    rpo_index: &[usize],
    mut a: usize,
    mut b: usize,
) -> Option<usize> {
    while a != b {
        while rpo_index[a] > rpo_index[b] {
            a = idom[a]?;
        }
        while rpo_index[b] > rpo_index[a] {
            b = idom[b]?;
        }
    }
    Some(a)
}

impl DomTree {
    pub(crate) fn compute(func: &SsaFunc) -> Result<Self, crate::OptError> {
        Self::of_graph(&successor_table(func), func.entry.0 as usize)
    }

    pub(crate) fn of_graph(succs: &[Vec<usize>], entry: usize) -> Result<Self, crate::OptError> {
        let n = succs.len();
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (block, out) in succs.iter().enumerate() {
            for &succ in out {
                preds[succ].push(block);
            }
        }
        let rpo = order(succs, entry);
        let mut rpo_index = vec![usize::MAX; n];
        for (i, &b) in rpo.iter().enumerate() {
            rpo_index[b] = i;
        }
        let mut idom: Vec<Option<usize>> = vec![None; n];
        idom[entry] = Some(entry);
        let mut changed = true;
        while changed {
            changed = false;
            for &b in &rpo {
                if b == entry {
                    continue;
                }
                let mut candidate: Option<usize> = None;
                for &p in &preds[b] {
                    if idom[p].is_none() {
                        continue;
                    }
                    candidate = Some(match candidate {
                        None => p,
                        Some(current) => {
                            intersect(&idom, &rpo_index, p, current).ok_or_else(|| {
                                crate::OptError::Internal(
                                    "dom: no common dominator during fixpoint".to_owned(),
                                )
                            })?
                        }
                    });
                }
                if candidate.is_some() && idom[b] != candidate {
                    idom[b] = candidate;
                    changed = true;
                }
            }
        }
        let mut children: Vec<Vec<u32>> = vec![Vec::new(); n];
        for (b, parent) in idom.iter().enumerate() {
            if let Some(parent) = *parent
                && parent != b
            {
                children[parent].push(b as u32);
            }
        }
        let mut tin = vec![UNREACHED; n];
        let mut tout = vec![UNREACHED; n];
        let mut clock = 0u32;
        let mut stack: Vec<(u32, usize)> = vec![(entry as u32, 0)];
        tin[entry] = clock;
        clock += 1;
        while let Some((block, next)) = stack.pop() {
            if let Some(&child) = children[block as usize].get(next) {
                stack.push((block, next + 1));
                tin[child as usize] = clock;
                clock += 1;
                stack.push((child, 0));
            } else {
                tout[block as usize] = clock;
                clock += 1;
            }
        }
        Ok(Self { tin, tout })
    }

    pub(crate) fn dominates(&self, a: usize, b: usize) -> bool {
        if self.tin[b] == UNREACHED {
            return true;
        }
        if self.tin[a] == UNREACHED {
            return false;
        }
        self.tin[a] <= self.tin[b] && self.tout[b] <= self.tout[a]
    }

    pub(crate) fn reachable(&self, block: usize) -> bool {
        self.tin[block] != UNREACHED
    }
}
