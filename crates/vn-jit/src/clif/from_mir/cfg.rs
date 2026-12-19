use rustc_hash::FxHashSet;
use vn_types::mir::MirProto;
use vn_types::ssa::SsaTerm;

use super::store::clif_ty;
use vn_types::ssa::{BlockId, ValueId};

pub(super) fn loop_may_collect(
    mir: &MirProto,
    preds: &[Vec<usize>],
    header: usize,
    latch: usize,
) -> bool {
    let mut seen = vec![false; mir.blocks.len()];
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
        mir.blocks[b]
            .insts
            .iter()
            .any(|i| super::view_invalidation::may_collect(mir, &i.op))
    })
}

pub(super) fn closure_of(
    mir: &MirProto,
    roots: &[usize],
    leaf: impl Fn(usize) -> bool,
) -> Vec<bool> {
    let mut seen = vec![false; mir.blocks.len()];
    let mut stack = roots.to_vec();
    while let Some(b) = stack.pop() {
        if b >= seen.len() || std::mem::replace(&mut seen[b], true) {
            continue;
        }
        if leaf(b) {
            continue;
        }
        stack.extend(normal_succs(mir, b));
        for inst in &mir.blocks[b].insts {
            if let Some(landing) = inst.try_landing()
                && let Some(e) = mir.catch_at(landing.ip as usize)
            {
                stack.push(e.block.0 as usize);
            }
        }
    }
    seen
}

pub(super) fn check_block_args(mir: &MirProto) -> Result<(), String> {
    let check = |from: usize, target: BlockId, args: &[ValueId]| -> Result<(), String> {
        let params = &mir.blocks[target.0 as usize].params;
        if params.len() != args.len() {
            return Err(format!(
                "from_mir: block {from} passes {} values to block {target}, which takes {}",
                args.len(),
                params.len()
            ));
        }
        for (&a, &p) in args.iter().zip(params) {
            let (ak, pk) = (mir.value_ty(a), mir.value_ty(p));
            if clif_ty(ak) != clif_ty(pk) {
                return Err(format!(
                    "from_mir: block {from} passes {ak:?} value {a} to {pk:?} parameter {p} of block {target}"
                ));
            }
        }
        Ok(())
    };
    for (b, blk) in mir.blocks.iter().enumerate() {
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

pub(super) fn normal_succs(mir: &MirProto, b: usize) -> Vec<usize> {
    match &mir.blocks[b].term {
        SsaTerm::Jump { target, .. } => vec![target.0 as usize],
        SsaTerm::Branch {
            then_blk, else_blk, ..
        } => vec![then_blk.0 as usize, else_blk.0 as usize],
        SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => Vec::new(),
    }
}

pub(super) fn dump(mir: &MirProto) {
    let name = &*mir.name;
    eprintln!(
        "clif: mir {name} entry={} nvalues={}",
        mir.entry,
        mir.values.len()
    );
    for (i, blk) in mir.blocks.iter().enumerate() {
        eprintln!(
            "clif: mir {name} b{i} params={:?} term={:?}",
            blk.params, blk.term
        );
        for inst in &blk.insts {
            let op = format!("{:?}", inst.op);
            let cut = op
                .char_indices()
                .nth(160)
                .map(|(j, _)| &op[..j])
                .unwrap_or(&op);
            eprintln!("clif: mir {name} b{i} v{:?} = {cut}", inst.dest);
        }
    }
}

pub(super) fn dominates(mir: &MirProto, dominator: usize, block: usize) -> bool {
    !closure_of(mir, &[mir.entry.0 as usize], |b| b == dominator)[block]
}

pub(super) fn values_used_across_blocks(mir: &MirProto) -> FxHashSet<ValueId> {
    let mut defined = vec![None; mir.values.len()];
    for (b, blk) in mir.blocks.iter().enumerate() {
        for inst in &blk.insts {
            if let Some(d) = inst.def() {
                defined[d.0 as usize] = Some(b);
            }
        }
    }
    let mut across = FxHashSet::default();
    for (b, blk) in mir.blocks.iter().enumerate() {
        for inst in &blk.insts {
            inst.for_each_use(|v| {
                if defined[v.0 as usize].is_some_and(|at| at != b) {
                    across.insert(v);
                }
            });
        }
    }
    across
}
