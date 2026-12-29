mod analyze;
mod casts;
mod facts;
mod induction;
mod math;
mod version_loops;
mod versioning;

use vn_types::mir::{ArithFacts, FlowGraph, MirProto};
use vn_types::ssa::ValueId;

pub(crate) fn prove(mir: &mut MirProto) {
    let graph = FlowGraph::of(mir);
    let (no_overflow, versions) =
        analyze::analyze(mir, &graph.preds, &graph.rpo_pos, &graph.reached);
    let in_range = induction::in_range_steps(mir, &graph.preds, &graph.rpo_pos, &graph.reached);
    let certain_casts = casts::certain(mir, &graph);
    mir.facts = ArithFacts {
        no_overflow: sorted(no_overflow),
        in_range: sorted(in_range),
        certain_casts: sorted(certain_casts),
    };
    version_loops::version_loops(mir, &versions);
}

fn sorted(set: impl IntoIterator<Item = ValueId>) -> Vec<ValueId> {
    let mut values: Vec<ValueId> = set.into_iter().collect();
    values.sort_unstable_by_key(|value| value.0);
    values
}
