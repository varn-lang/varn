use std::collections::BTreeSet;

use vn_types::mir::{MirOp, MirProto, ViewKind};
use vn_types::ssa::ValueId;

pub(super) fn fresh_at_every_use(mir: &MirProto, successors: &[Vec<usize>]) -> Result<(), String> {
    let mut stale_in: Vec<BTreeSet<ValueId>> = vec![BTreeSet::new(); mir.blocks.len()];
    let mut views: BTreeSet<ValueId> = BTreeSet::new();
    let mut work: Vec<usize> = (0..mir.blocks.len()).rev().collect();
    while let Some(block) = work.pop() {
        let mut stale = stale_in[block].clone();
        for inst in &mir.blocks[block].insts {
            let mut invalid = None;
            if let MirOp::RefreshView { view, .. } = &inst.op {
                stale.remove(view);
            }
            if !matches!(inst.op, MirOp::Source(_)) {
                inst.op.for_each_use(|value| {
                    if stale.contains(&value) {
                        invalid = Some(value);
                    }
                });
            }
            if let Some(view) = invalid {
                return Err(format!(
                    "{}: view v{} is used in b{block} after it was invalidated",
                    mir.name, view.0
                ));
            }
            if !mir.keeps_views(&inst.op) {
                stale.extend(views.iter().copied());
            }
            if let (MirOp::ArrayView { kind, .. }, Some(dest)) = (&inst.op, inst.dest) {
                if *kind != ViewKind::Text {
                    views.insert(dest);
                }
                stale.remove(&dest);
            }
        }
        for &next in &successors[block] {
            let before = stale_in[next].len();
            stale_in[next].extend(stale.iter().copied());
            if stale_in[next].len() != before {
                work.push(next);
            }
        }
    }
    Ok(())
}
