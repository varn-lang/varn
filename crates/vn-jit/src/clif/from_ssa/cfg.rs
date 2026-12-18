use rustc_hash::FxHashSet;
use vn_types::ssa::{SsaProto, SsaTerm};

use super::store::clif_ty;
use vn_types::ssa::{BlockId, ValueId};

pub(super) fn predecessors(ssa: &SsaProto) -> Vec<Vec<usize>> {
    let mut preds = vec![Vec::new(); ssa.blocks.len()];
    for (b, blk) in ssa.blocks.iter().enumerate() {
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
                && let Some(e) = ssa.catch_at(landing.ip as usize)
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

pub(super) fn loop_may_collect(
    ssa: &SsaProto,
    preds: &[Vec<usize>],
    header: usize,
    latch: usize,
) -> bool {
    let mut seen = vec![false; ssa.blocks.len()];
    seen[header] = true;
    let mut stack = vec![latch];
    let mut body = vec![header];
    while let Some(b) = stack.pop() {
        if std::mem::replace(&mut seen[b], true) {
            continue;
        }
        body.push(b);
        stack.extend(preds[b].iter().copied());
    }
    body.iter().any(|&b| {
        ssa.blocks[b]
            .insts
            .iter()
            .any(|i| super::view_invalidation::may_collect(ssa, &i.op))
    })
}

pub(super) fn order(ssa: &SsaProto, entry: usize) -> Vec<usize> {
    let n = ssa.blocks.len();
    let mut visited = vec![false; n];
    let mut post = Vec::with_capacity(n);
    let mut stack: Vec<(usize, u8)> = vec![(entry, 0)];
    visited[entry] = true;
    while let Some(&(b, stage)) = stack.last() {
        stack.last_mut().unwrap().1 += 1;
        let mut succs: Vec<usize> = match &ssa.blocks[b].term {
            SsaTerm::Jump { target, .. } => vec![target.0 as usize],
            SsaTerm::Branch {
                then_blk, else_blk, ..
            } => vec![else_blk.0 as usize, then_blk.0 as usize],
            SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => Vec::new(),
        };
        for inst in &ssa.blocks[b].insts {
            if let Some(landing) = inst.try_landing()
                && let Some(e) = ssa.catch_at(landing.ip as usize)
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

pub(super) fn closure_of(
    ssa: &SsaProto,
    roots: &[usize],
    leaf: impl Fn(usize) -> bool,
) -> Vec<bool> {
    let mut seen = vec![false; ssa.blocks.len()];
    let mut stack = roots.to_vec();
    while let Some(b) = stack.pop() {
        if b >= seen.len() || std::mem::replace(&mut seen[b], true) {
            continue;
        }
        if leaf(b) {
            continue;
        }
        stack.extend(normal_succs(ssa, b));
        for inst in &ssa.blocks[b].insts {
            if let Some(landing) = inst.try_landing()
                && let Some(e) = ssa.catch_at(landing.ip as usize)
            {
                stack.push(e.block.0 as usize);
            }
        }
    }
    seen
}

pub(super) fn check_block_args(ssa: &SsaProto) -> Result<(), String> {
    let check = |from: usize, target: BlockId, args: &[ValueId]| -> Result<(), String> {
        let params = &ssa.blocks[target.0 as usize].params;
        if params.len() != args.len() {
            return Err(format!(
                "from_ssa: block {from} passes {} values to block {target}, which takes {}",
                args.len(),
                params.len()
            ));
        }
        for (&a, &p) in args.iter().zip(params) {
            let (ak, pk) = (ssa.value_ty(a), ssa.value_ty(p));
            if clif_ty(ak) != clif_ty(pk) {
                return Err(format!(
                    "from_ssa: block {from} passes {ak:?} value {a} to {pk:?} parameter {p} of block {target}"
                ));
            }
        }
        Ok(())
    };
    for (b, blk) in ssa.blocks.iter().enumerate() {
        match &blk.term {
            SsaTerm::Jump { target, args } => check(b, *target, args)?,
            SsaTerm::Branch {
                then_blk,
                then_args,
                else_blk,
                else_args,
                ..
            } => {
                check(b, *then_blk, then_args)?;
                check(b, *else_blk, else_args)?;
            }
            SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => {}
        }
    }
    Ok(())
}

pub(super) fn loop_body(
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

pub(super) fn normal_succs(ssa: &SsaProto, b: usize) -> Vec<usize> {
    match &ssa.blocks[b].term {
        SsaTerm::Jump { target, .. } => vec![target.0 as usize],
        SsaTerm::Branch {
            then_blk, else_blk, ..
        } => vec![then_blk.0 as usize, else_blk.0 as usize],
        SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => Vec::new(),
    }
}

pub(super) fn dump(ssa: &SsaProto) {
    let name = &*ssa.name;
    eprintln!(
        "clif: ssa {name} entry={} nvalues={}",
        ssa.entry,
        ssa.values.len()
    );
    for (i, blk) in ssa.blocks.iter().enumerate() {
        eprintln!(
            "clif: ssa {name} b{i} params={:?} term={:?}",
            blk.params, blk.term
        );
        for inst in &blk.insts {
            let op = format!("{:?}", inst.op);
            let cut = op
                .char_indices()
                .nth(160)
                .map(|(j, _)| &op[..j])
                .unwrap_or(&op);
            eprintln!("clif: ssa {name} b{i} v{:?} = {cut}", inst.dest);
        }
    }
}
