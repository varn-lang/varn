use super::const_fold::{fold_inst, fold_tag, known_tag};
use crate::ssa::dom::DomTree;
use crate::ssa::ir::{BlockId, Inst, SsaFunc, Terminator, Value, ValueDef};
use rustc_hash::{FxHashMap, FxHashSet};
use vn_types::ssa::SsaOp;

const COPIED_INSTS: usize = 8;

#[derive(Default)]
struct Known {
    constants: FxHashMap<Value, SsaOp>,
    tags: FxHashMap<Value, i64>,
}

impl Known {
    fn of(func: &SsaFunc) -> Self {
        let mut known = Self::default();
        for inst in func.blocks.iter().flat_map(|block| &block.insts) {
            known.note(func, inst);
        }
        known
    }

    fn note(&mut self, func: &SsaFunc, inst: &Inst) {
        let Some(dest) = inst.dest else {
            return;
        };
        if inst.kind.is_constant() {
            self.constants.insert(dest, inst.kind.clone());
        } else if let Some(tag) = known_tag(func, &inst.kind, &self.tags) {
            self.tags.insert(dest, tag);
        } else if let Some(folded) =
            fold_inst(&inst.kind, &self.constants).or_else(|| fold_tag(&inst.kind, &self.tags))
        {
            self.constants.insert(dest, folded);
        }
    }

    fn answer(&self, cond: Value) -> Option<bool> {
        if let Some(SsaOp::ConstBool(answer)) = self.constants.get(&cond) {
            Some(*answer)
        } else {
            None
        }
    }
}

struct Arrival {
    pred: usize,
    answer: bool,
}

struct Choice {
    block: usize,
    arrivals: Vec<Arrival>,
    carried: [Vec<Value>; 2],
}

pub fn run(func: &mut SsaFunc) -> bool {
    let candidates: Vec<usize> = (0..func.blocks.len())
        .filter(|&block| decides_on_a_variant(func, block))
        .collect();
    if candidates.is_empty() {
        return false;
    }
    let known = Known::of(func);
    let Ok(dom) = DomTree::compute(func) else {
        return false;
    };
    let Some(choice) = candidates
        .into_iter()
        .find_map(|block| choice(func, &dom, &known, block))
    else {
        return false;
    };
    thread(func, &dom, choice);
    crate::ssa::verify::recompute_preds(func);
    true
}

fn is_copyable(kind: &SsaOp) -> bool {
    let reads_only = matches!(
        kind,
        SsaOp::GetEnumTag { .. } | SsaOp::Binary { .. } | SsaOp::Cast { .. }
    );
    kind.is_constant() || (reads_only && kind.effects().removable)
}

fn decides_on_a_variant(func: &SsaFunc, block: usize) -> bool {
    let held = &func.blocks[block];
    let reads_a_tag = (held.insts.iter()).any(|inst| matches!(inst.kind, SsaOp::GetEnumTag { .. }));
    reads_a_tag
        && block != func.entry.0 as usize
        && held.insts.len() <= COPIED_INSTS
        && held.insts.iter().all(|inst| is_copyable(&inst.kind))
        && branch_targets(&held.term).is_some_and(|[then_blk, else_blk]| then_blk != else_blk)
}

fn branch_targets(term: &Terminator) -> Option<[BlockId; 2]> {
    if let Terminator::Branch {
        then_blk, else_blk, ..
    } = term
    {
        Some([*then_blk, *else_blk])
    } else {
        None
    }
}

fn choice(func: &SsaFunc, dom: &DomTree, known: &Known, block: usize) -> Option<Choice> {
    let held = &func.blocks[block];
    let heads_a_loop = (held.preds.iter()).any(|pred| dom.dominates(block, pred.0 as usize));
    if heads_a_loop || !dom.reachable(block) {
        return None;
    }
    let Terminator::Branch { cond, .. } = &held.term else {
        return None;
    };
    let arrivals: Vec<Arrival> = held
        .preds
        .iter()
        .filter(|pred| dom.reachable(pred.0 as usize))
        .filter_map(|pred| {
            let pred = pred.0 as usize;
            let answer = answer_from(func, known, block, pred, *cond)?;
            Some(Arrival { pred, answer })
        })
        .collect();
    if arrivals.is_empty() {
        return None;
    }
    let targets = branch_targets(&held.term)?;
    Some(Choice {
        block,
        arrivals,
        carried: carried_values(func, dom, block, targets)?,
    })
}

fn answer_from(
    func: &SsaFunc,
    known: &Known,
    block: usize,
    pred: usize,
    cond: Value,
) -> Option<bool> {
    let Terminator::Jump { target, args } = &func.blocks[pred].term else {
        return None;
    };
    if target.0 as usize != block {
        return None;
    }
    let held = &func.blocks[block];
    let mut arriving = Known {
        constants: FxHashMap::default(),
        tags: FxHashMap::default(),
    };
    for (&param, given) in held.params.iter().zip(args) {
        if let Some(&tag) = known.tags.get(given) {
            arriving.tags.insert(param, tag);
        }
        if let Some(constant) = known.constants.get(given) {
            arriving.constants.insert(param, constant.clone());
        }
    }
    for inst in &held.insts {
        inst.kind.for_each_use(|used| {
            if let Some(constant) = known.constants.get(&used) {
                arriving.constants.insert(used, constant.clone());
            }
        });
    }
    for inst in &held.insts {
        arriving.note(func, inst);
    }
    arriving.answer(cond)
}

fn carried_values(
    func: &SsaFunc,
    dom: &DomTree,
    block: usize,
    targets: [BlockId; 2],
) -> Option<[Vec<Value>; 2]> {
    let held = &func.blocks[block];
    let own: FxHashSet<Value> = held
        .params
        .iter()
        .copied()
        .chain(held.insts.iter().filter_map(|inst| inst.dest))
        .collect();
    let alone = targets.map(|target| func.block(target).preds == [BlockId(block as u32)]);
    let mut carried = [Vec::new(), Vec::new()];
    for (at, reader) in func.blocks.iter().enumerate() {
        if at == block || !dom.reachable(at) {
            continue;
        }
        let mut read = Vec::new();
        let mut note = |value: Value| {
            if own.contains(&value) {
                read.push(value);
            }
        };
        for inst in &reader.insts {
            inst.kind.for_each_use(&mut note);
        }
        reader.term.for_each_use(&mut note);
        if read.is_empty() {
            continue;
        }
        let side =
            (0..2).find(|&side| alone[side] && dom.dominates(targets[side].0 as usize, at))?;
        for value in read {
            if !carried[side].contains(&value) {
                carried[side].push(value);
            }
        }
    }
    Some(carried)
}

fn fresh(func: &mut SsaFunc, like: Value) -> Value {
    let value = Value(func.values.len() as u32);
    let ty = func.value_ty(like);
    func.values.push(ValueDef { ty });
    value
}

fn read_through(names: &FxHashMap<Value, Value>, value: Value) -> Value {
    names.get(&value).copied().unwrap_or(value)
}

fn thread(func: &mut SsaFunc, dom: &DomTree, choice: Choice) {
    let Choice {
        block,
        arrivals,
        carried,
    } = choice;
    let Terminator::Branch {
        cond,
        then_blk,
        mut then_args,
        else_blk,
        mut else_args,
    } = func.blocks[block].term.clone()
    else {
        return;
    };
    for (target, values) in [then_blk, else_blk].into_iter().zip(&carried) {
        carry_into(func, dom, target, values);
    }
    then_args.extend(&carried[0]);
    else_args.extend(&carried[1]);

    let line = (func.blocks[block].term_line, func.blocks[block].term_scope);
    for Arrival { pred, answer } in arrivals {
        let Terminator::Jump { args, .. } = func.blocks[pred].term.clone() else {
            continue;
        };
        let mut names: FxHashMap<Value, Value> = (func.blocks[block].params.iter().copied())
            .zip(args)
            .collect();
        for mut inst in func.blocks[block].insts.clone() {
            inst.kind
                .for_each_use_mut(|used| *used = read_through(&names, *used));
            if let Some(dest) = inst.dest {
                let copy = fresh(func, dest);
                names.insert(dest, copy);
                inst.dest = Some(copy);
            }
            func.blocks[pred].insts.push(inst);
        }
        let (target, given) = if answer {
            (then_blk, &then_args)
        } else {
            (else_blk, &else_args)
        };
        let held = &mut func.blocks[pred];
        held.term = Terminator::Jump {
            target,
            args: (given.iter())
                .map(|value| read_through(&names, *value))
                .collect(),
        };
        (held.term_line, held.term_scope) = line;
    }
    func.blocks[block].term = Terminator::Branch {
        cond,
        then_blk,
        then_args,
        else_blk,
        else_args,
    };
}

fn carry_into(func: &mut SsaFunc, dom: &DomTree, target: BlockId, values: &[Value]) {
    if values.is_empty() {
        return;
    }
    let mut names: FxHashMap<Value, Value> = FxHashMap::default();
    for &value in values {
        let param = fresh(func, value);
        names.insert(value, param);
        func.block_mut(target).params.push(param);
    }
    let inside: Vec<usize> = (0..func.blocks.len())
        .filter(|&at| dom.reachable(at) && dom.dominates(target.0 as usize, at))
        .collect();
    for at in inside {
        let held = &mut func.blocks[at];
        for inst in &mut held.insts {
            inst.kind
                .for_each_use_mut(|used| *used = read_through(&names, *used));
        }
        held.term
            .for_each_use_mut(|used| *used = read_through(&names, *used));
    }
}
