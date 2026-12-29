use crate::ssa::dom::DomTree;
use crate::ssa::ir::{BlockId, SsaFunc, Terminator, Value};
use rustc_hash::{FxHashMap, FxHashSet};

struct Choice {
    block: usize,
    params: Vec<Value>,
    decision: Terminator,
    line: (u32, u32),
}

pub fn run(func: &mut SsaFunc) -> bool {
    let choices = choices(func);
    if choices.is_empty() {
        return false;
    }
    let Ok(dom) = DomTree::compute(func) else {
        return false;
    };
    let mut changed = false;
    for choice in choices {
        for pred in 0..func.blocks.len() {
            let Terminator::Jump { target, args } = &func.blocks[pred].term else {
                continue;
            };
            let arrives = target.0 as usize == choice.block && dom.reachable(pred);
            if !arrives {
                continue;
            }
            let given: FxHashMap<Value, Value> = choice
                .params
                .iter()
                .copied()
                .zip(args.iter().copied())
                .collect();
            let mut decision = choice.decision.clone();
            decision.for_each_use_mut(|value| {
                if let Some(&known) = given.get(value) {
                    *value = known;
                }
            });
            let block = &mut func.blocks[pred];
            block.term = decision;
            (block.term_line, block.term_scope) = choice.line;
            changed = true;
        }
    }
    if changed {
        crate::ssa::verify::recompute_preds(func);
    }
    changed
}

fn choices(func: &SsaFunc) -> Vec<Choice> {
    let candidates: Vec<usize> = (0..func.blocks.len())
        .filter(|&block| decides_on_a_param(func, block))
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    let Ok(dom) = DomTree::compute(func) else {
        return Vec::new();
    };
    let used_elsewhere = values_read_outside_their_block(func);
    let mut taken: FxHashSet<usize> = FxHashSet::default();
    let mut out = Vec::new();
    for block in candidates {
        let held = &func.blocks[block];
        let heads_a_loop = held
            .preds
            .iter()
            .any(|pred| dom.dominates(block, pred.0 as usize));
        let escapes = held.params.iter().any(|p| used_elsewhere.contains(p));
        let follows_a_choice = held.preds.iter().any(|p| taken.contains(&(p.0 as usize)));
        let (then_blk, else_blk) = targets(&held.term);
        let precedes_a_choice = [then_blk, else_blk]
            .into_iter()
            .flatten()
            .any(|next| taken.contains(&(next.0 as usize)));
        if heads_a_loop || escapes || follows_a_choice || precedes_a_choice {
            continue;
        }
        taken.insert(block);
        out.push(Choice {
            block,
            params: held.params.clone(),
            decision: held.term.clone(),
            line: (held.term_line, held.term_scope),
        });
    }
    out
}

fn targets(term: &Terminator) -> (Option<BlockId>, Option<BlockId>) {
    match term {
        Terminator::Branch {
            then_blk, else_blk, ..
        } => (Some(*then_blk), Some(*else_blk)),
        Terminator::Jump { .. }
        | Terminator::Return(_)
        | Terminator::Throw(_)
        | Terminator::Unreachable => (None, None),
    }
}

fn decides_on_a_param(func: &SsaFunc, block: usize) -> bool {
    let held = &func.blocks[block];
    let on_param = matches!(
        &held.term,
        Terminator::Branch { cond, .. } if held.params.contains(cond)
    );
    on_param && held.insts.is_empty() && block != func.entry.0 as usize
}

fn values_read_outside_their_block(func: &SsaFunc) -> FxHashSet<Value> {
    let mut home: FxHashMap<Value, usize> = FxHashMap::default();
    for (b, block) in func.blocks.iter().enumerate() {
        home.extend(block.params.iter().map(|&param| (param, b)));
    }
    let mut out = FxHashSet::default();
    for (b, block) in func.blocks.iter().enumerate() {
        let mut note = |value: Value| {
            if home.get(&value).is_some_and(|&at| at != b) {
                out.insert(value);
            }
        };
        for inst in &block.insts {
            inst.kind.for_each_use(&mut note);
        }
        block.term.for_each_use(&mut note);
    }
    out
}
