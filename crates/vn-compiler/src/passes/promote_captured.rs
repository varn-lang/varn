use rustc_hash::{FxHashMap, FxHashSet};
use vn_tir::BackendTy;
use vn_types::ssa::{SsaOp, SsaUpvalue};

use crate::ssa::dom::block_successors;
use crate::ssa::ir::{BlockId, SsaFunc, SsaVar, Terminator, Value, ValueDef};

pub fn run(func: &mut SsaFunc) -> bool {
    if insts(func).any(|kind| matches!(kind, SsaOp::Try { .. })) {
        return false;
    }
    let Some(order) = reverse_postorder(func) else {
        return false;
    };
    let mut vars = private_vars(func);
    let live: FxHashMap<SsaVar, Vec<bool>> = vars
        .iter()
        .map(|(var, _)| (*var, live_in(func, *var, &order)))
        .collect();
    vars.retain(|(var, _)| !live[var][func.entry.0 as usize]);
    if vars.is_empty() {
        return false;
    }

    let mut entering = vec![Vec::new(); func.blocks.len()];
    for (b, block) in func.blocks.iter().enumerate() {
        for target in block_successors(block) {
            entering[target.0 as usize].push(b);
        }
    }
    let mut merged: FxHashMap<(usize, SsaVar), Value> = FxHashMap::default();
    for &b in &order {
        if entering[b].len() < 2 {
            continue;
        }
        for (var, ty) in &vars {
            if live[var][b] {
                let param = Value(func.values.len() as u32);
                func.values.push(ValueDef { ty: *ty });
                func.blocks[b].params.push(param);
                merged.insert((b, *var), param);
            }
        }
    }

    let promoted: FxHashSet<SsaVar> = vars.iter().map(|(var, _)| *var).collect();
    let mut leaving: Vec<FxHashMap<SsaVar, Value>> = vec![FxHashMap::default(); func.blocks.len()];
    let mut loaded: FxHashMap<Value, Value> = FxHashMap::default();
    for &b in &order {
        let mut held = match entering[b][..] {
            [only] => leaving[only].clone(),
            _ => vars
                .iter()
                .filter_map(|(var, _)| Some((*var, *merged.get(&(b, *var))?)))
                .collect(),
        };
        func.blocks[b].insts.retain_mut(|inst| {
            if let SsaOp::StoreCaptured { var, value } = &inst.kind
                && promoted.contains(var)
            {
                held.insert(*var, *value);
                return false;
            }
            if let SsaOp::LoadCaptured { var } = &inst.kind
                && promoted.contains(var)
            {
                if let Some(dest) = inst.dest {
                    loaded.insert(dest, held[var]);
                }
                return false;
            }
            if let SsaOp::CloseUpvalues { vars } = &mut inst.kind {
                vars.retain(|var| !promoted.contains(var));
                return !vars.is_empty();
            }
            true
        });
        let pass_on = |target: BlockId, args: &mut Vec<Value>| {
            args.extend(
                vars.iter()
                    .filter(|(var, _)| merged.contains_key(&(target.0 as usize, *var)))
                    .map(|(var, _)| held[var]),
            );
        };
        match &mut func.blocks[b].term {
            Terminator::Jump { target, args } => pass_on(*target, args),
            Terminator::Branch {
                then_blk,
                then_args,
                else_blk,
                else_args,
                ..
            } => {
                pass_on(*then_blk, then_args);
                pass_on(*else_blk, else_args);
            }
            Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => {}
        }
        leaving[b] = held;
    }
    func.replace_uses_batch(&loaded);
    crate::ssa::verify::recompute_preds(func);
    true
}

fn insts(func: &SsaFunc) -> impl Iterator<Item = &SsaOp> {
    func.blocks
        .iter()
        .flat_map(|block| &block.insts)
        .map(|inst| &inst.kind)
}

fn private_vars(func: &SsaFunc) -> Vec<(SsaVar, BackendTy)> {
    let mut shared: FxHashSet<SsaVar> = FxHashSet::default();
    let mut vars: Vec<(SsaVar, BackendTy)> = Vec::new();
    let mut note = |var: SsaVar, ty: BackendTy, shared: &mut FxHashSet<SsaVar>| match vars
        .iter()
        .find(|(known, _)| *known == var)
    {
        Some((_, known)) if *known == ty => {}
        Some(_) => {
            shared.insert(var);
        }
        None => vars.push((var, ty)),
    };
    for inst in func.blocks.iter().flat_map(|block| &block.insts) {
        if let SsaOp::StoreCaptured { var, value } = &inst.kind {
            note(*var, func.value_ty(*value), &mut shared);
        } else if let (SsaOp::LoadCaptured { var }, Some(dest)) = (&inst.kind, inst.dest) {
            note(*var, func.value_ty(dest), &mut shared);
        } else if let SsaOp::MakeClosure { upvalues, .. } = &inst.kind {
            for upvalue in upvalues {
                if let SsaUpvalue::Captured(var) = upvalue {
                    shared.insert(*var);
                }
            }
        }
    }
    vars.retain(|(var, _)| !shared.contains(var));
    vars
}

fn live_in(func: &SsaFunc, var: SsaVar, order: &[usize]) -> Vec<bool> {
    let first_touch: Vec<Option<bool>> = func
        .blocks
        .iter()
        .map(|block| {
            block.insts.iter().find_map(|inst| {
                if let SsaOp::LoadCaptured { var: read } = &inst.kind {
                    (*read == var).then_some(true)
                } else if let SsaOp::StoreCaptured { var: written, .. } = &inst.kind {
                    (*written == var).then_some(false)
                } else {
                    None
                }
            })
        })
        .collect();
    let mut live = vec![false; func.blocks.len()];
    let mut changed = true;
    while changed {
        changed = false;
        for &b in order.iter().rev() {
            let now = first_touch[b].unwrap_or_else(|| {
                block_successors(&func.blocks[b])
                    .iter()
                    .any(|next| live[next.0 as usize])
            });
            changed |= now != live[b];
            live[b] = now;
        }
    }
    live
}

fn reverse_postorder(func: &SsaFunc) -> Option<Vec<usize>> {
    let mut seen = vec![false; func.blocks.len()];
    let mut order = Vec::with_capacity(func.blocks.len());
    let entry = func.entry.0 as usize;
    let mut stack = vec![(entry, block_successors(&func.blocks[entry]))];
    seen[entry] = true;
    while let Some((block, pending)) = stack.last_mut() {
        if let Some(next) = pending.pop() {
            let next = next.0 as usize;
            if !std::mem::replace(&mut seen[next], true) {
                stack.push((next, block_successors(&func.blocks[next])));
            }
        } else {
            order.push(*block);
            stack.pop();
        }
    }
    order.reverse();
    (order.len() == func.blocks.len()).then_some(order)
}
