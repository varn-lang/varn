use rustc_hash::FxHashSet;
use vn_types::mir::{MirInst, MirProto, ViewKind};
use vn_types::ssa::SsaOp;

use super::jumps_to;
use crate::ssa::dom::DomTree;

struct Loop {
    header: usize,
    preheader: usize,
    body: FxHashSet<usize>,
    stored_globals: FxHashSet<u32>,
    repaired_in: FxHashSet<usize>,
    keeps_arrays: bool,
    suspends: bool,
}

impl Loop {
    fn holds(&self, kind: ViewKind) -> bool {
        match kind {
            ViewKind::Array(_) | ViewKind::Bytes => self.keeps_arrays,
            ViewKind::Text => !self.suspends,
        }
    }
}

static NOTHING_TO_REPAIR: FxHashSet<usize> = FxHashSet::with_hasher(rustc_hash::FxBuildHasher);

pub(super) struct ViewHome<'a> {
    pub preheader: usize,
    pub repaired_in: &'a FxHashSet<usize>,
}

fn repairable(mir: &MirProto, block: usize) -> bool {
    mir.blocks[block].cold
        && mir.blocks[block].insts.iter().all(|inst| {
            inst.op
                .source()
                .is_none_or(|op| !op.effects().suspends && inst.resume.is_none())
        })
}

pub(super) struct Loops {
    invariant: Vec<Loop>,
    has_try: bool,
}

impl Loops {
    pub(super) fn find(mir: &MirProto) -> Result<Self, crate::OptError> {
        let successors: Vec<Vec<usize>> = mir
            .blocks
            .iter()
            .map(crate::mir::verify::successors)
            .collect();
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); successors.len()];
        for (block, out) in successors.iter().enumerate() {
            for &target in out {
                preds[target].push(block);
            }
        }
        let dom = DomTree::of_graph(&successors, mir.entry.0 as usize)?;
        let has_try = mir
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .any(|i| matches!(i.op.source(), Some(SsaOp::Try { .. })));
        let mut invariant = Vec::new();
        for header in 0..mir.blocks.len() {
            let latches: Vec<usize> = preds[header]
                .iter()
                .copied()
                .filter(|&p| dom.reachable(p) && dom.dominates(header, p))
                .collect();
            if latches.is_empty() {
                continue;
            }
            let mut body = FxHashSet::default();
            body.insert(header);
            let mut stack = latches;
            while let Some(block) = stack.pop() {
                if body.insert(block) {
                    stack.extend(preds[block].iter().copied());
                }
            }
            let outside: Vec<usize> = preds[header]
                .iter()
                .copied()
                .filter(|p| !body.contains(p) && dom.reachable(*p))
                .collect();
            let [preheader] = outside[..] else {
                continue;
            };
            if !jumps_to(&mir.blocks[preheader].term, header) {
                continue;
            }
            let insts = || body.iter().flat_map(|&b| &mir.blocks[b].insts);
            let loses = |&block: &usize| {
                mir.blocks[block]
                    .insts
                    .iter()
                    .any(|i| !mir.keeps_views(&i.op))
            };
            let repaired_in: FxHashSet<usize> = body.iter().copied().filter(loses).collect();
            let keeps_arrays = repaired_in.is_empty()
                || (!has_try && repaired_in.iter().all(|&block| repairable(mir, block)));
            let suspends = insts().any(|inst| {
                inst.resume.is_some() || inst.op.source().is_some_and(|op| op.effects().suspends)
            });
            let stored_globals = insts()
                .filter_map(|i| match i.op.source() {
                    Some(SsaOp::StoreGlobalIdx { slot, .. }) => Some(*slot),
                    Some(_) | None => None,
                })
                .collect();
            invariant.push(Loop {
                header,
                preheader,
                body,
                stored_globals,
                repaired_in,
                keeps_arrays,
                suspends,
            });
        }
        invariant.sort_by_key(|l| (std::cmp::Reverse(l.body.len()), l.header));
        Ok(Self { invariant, has_try })
    }

    pub(super) fn has_try(&self) -> bool {
        self.has_try
    }

    pub(super) fn home_for(
        &self,
        block: usize,
        operand_block: usize,
        kind: ViewKind,
    ) -> Option<ViewHome<'_>> {
        self.invariant
            .iter()
            .find(|l| l.holds(kind) && l.body.contains(&block) && !l.body.contains(&operand_block))
            .map(|l| ViewHome {
                preheader: l.preheader,
                repaired_in: match kind {
                    ViewKind::Array(_) | ViewKind::Bytes => &l.repaired_in,
                    ViewKind::Text => &NOTHING_TO_REPAIR,
                },
            })
    }

    pub(super) fn hoist_target(
        &self,
        mir: &MirProto,
        block: usize,
        inst: &MirInst,
        defined_in: &[usize],
    ) -> Option<usize> {
        let op = inst.op.source()?;
        self.invariant
            .iter()
            .find(|l| {
                if !l.body.contains(&block) || !l.repaired_in.is_empty() {
                    return false;
                }
                if let SsaOp::LoadGlobalIdx(slot) = op {
                    !l.stored_globals.contains(slot)
                } else if let SsaOp::ArrayLength { operand } = op {
                    block == l.header
                        && !l.body.contains(&defined_in[operand.0 as usize])
                        && mir.value_ty(*operand) == vn_types::register_meta::SlotKind::Ref
                } else {
                    false
                }
            })
            .map(|l| l.preheader)
    }
}
