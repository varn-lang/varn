use rustc_hash::FxHashSet;

use super::MirProto;
use crate::ssa::{BlockId, SsaTerm};

pub struct FlowGraph {
    pub rpo: Vec<usize>,
    pub rpo_pos: Vec<usize>,
    pub reached: Vec<bool>,
    pub preds: Vec<Vec<usize>>,
}

pub type LoopBody = FxHashSet<usize>;

impl FlowGraph {
    pub fn loops(&self) -> Vec<LoopBody> {
        self.rpo
            .iter()
            .map(|&header| self.loop_body(header))
            .filter(|body| !body.is_empty())
            .collect()
    }

    pub fn of(mir: &MirProto) -> Self {
        let rpo = order(mir, mir.entry.0 as usize);
        let mut rpo_pos = vec![0usize; mir.blocks.len()];
        let mut reached = vec![false; mir.blocks.len()];
        for (position, &block) in rpo.iter().enumerate() {
            rpo_pos[block] = position;
            reached[block] = true;
        }
        Self {
            rpo,
            rpo_pos,
            reached,
            preds: predecessors(mir),
        }
    }

    pub fn loop_body(&self, header: usize) -> FxHashSet<usize> {
        loop_body(&self.preds, &self.rpo_pos, &self.reached, header)
    }
}

fn predecessors(mir: &MirProto) -> Vec<Vec<usize>> {
    let mut preds = vec![Vec::new(); mir.blocks.len()];
    for (b, blk) in mir.blocks.iter().enumerate() {
        let succs: &[BlockId] = match &blk.term {
            SsaTerm::Jump { target, .. } => std::slice::from_ref(target),
            SsaTerm::Branch {
                then_blk, else_blk, ..
            } => &[*then_blk, *else_blk],
            SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => &[],
        };
        for s in succs {
            preds[s.0 as usize].push(b);
        }
        for inst in &blk.insts {
            if let Some(landing) = inst.try_landing()
                && let Some(e) = mir.catch_at(landing.ip as usize)
            {
                let h = e.block.0 as usize;
                if h < preds.len() && !preds[h].contains(&b) {
                    preds[h].push(b);
                }
            }
        }
    }
    preds
}

fn order(mir: &MirProto, entry: usize) -> Vec<usize> {
    let n = mir.blocks.len();
    let mut visited = vec![false; n];
    let mut post = Vec::with_capacity(n);
    let mut stack: Vec<(usize, u8)> = vec![(entry, 0)];
    visited[entry] = true;
    while let Some(&(b, stage)) = stack.last() {
        stack.last_mut().unwrap().1 += 1;
        let mut succs: Vec<usize> = match &mir.blocks[b].term {
            SsaTerm::Jump { target, .. } => vec![target.0 as usize],
            SsaTerm::Branch {
                then_blk, else_blk, ..
            } => vec![else_blk.0 as usize, then_blk.0 as usize],
            SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => Vec::new(),
        };
        for inst in &mir.blocks[b].insts {
            if let Some(landing) = inst.try_landing()
                && let Some(e) = mir.catch_at(landing.ip as usize)
            {
                let h = e.block.0 as usize;
                if h < n && !succs.contains(&h) {
                    succs.insert(0, h);
                }
            }
        }
        match succs.get(stage as usize) {
            Some(&s) => {
                if !visited[s] {
                    visited[s] = true;
                    stack.push((s, 0));
                }
            }
            None => {
                post.push(b);
                stack.pop();
            }
        }
    }
    post.into_iter().rev().collect()
}

pub fn loop_body(
    preds: &[Vec<usize>],
    rpo_pos: &[usize],
    reached: &[bool],
    header: usize,
) -> FxHashSet<usize> {
    let live = |p: &usize| reached[*p];
    let latches: Vec<usize> = preds[header]
        .iter()
        .filter(|p| live(p))
        .copied()
        .filter(|&p| rpo_pos[header] <= rpo_pos[p])
        .collect();
    let mut body = FxHashSet::default();
    if latches.is_empty() {
        return body;
    }
    body.insert(header);
    let mut stack = latches;
    while let Some(b) = stack.pop() {
        if body.insert(b) {
            stack.extend(preds[b].iter().filter(|p| live(p)).copied());
        }
    }
    let single_entry = body.iter().filter(|&&b| b != header).all(|&b| {
        preds[b]
            .iter()
            .filter(|p| live(p))
            .all(|p| body.contains(p))
    });
    if !single_entry {
        body.clear();
    }
    body
}
