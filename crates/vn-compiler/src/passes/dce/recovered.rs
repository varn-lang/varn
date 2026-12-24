use super::purity::faults_out_of_range;
use super::trivial_phi::remove_param;
use crate::ssa::ir::{BlockId, Inst, SsaFunc, SsaVar, Terminator, Value};
use rustc_hash::FxHashSet;
use vn_types::ssa::{SsaOp, SsaUpvalue};

#[derive(Clone, Copy)]
enum Origin {
    Param { block: usize, pos: usize },
    Inst { block: usize, index: usize },
}

struct Demand {
    values: Vec<bool>,
    vars: FxHashSet<SsaVar>,
    pending: Vec<Value>,
}

impl Demand {
    fn need(&mut self, value: Value) {
        if !std::mem::replace(&mut self.values[value.0 as usize], true) {
            self.pending.push(value);
        }
    }
}

fn shared_with_closures(func: &SsaFunc) -> FxHashSet<SsaVar> {
    let mut shared = FxHashSet::default();
    for inst in func.blocks.iter().flat_map(|block| &block.insts) {
        if let SsaOp::MakeClosure { upvalues, .. } = &inst.kind {
            shared.extend(upvalues.iter().filter_map(|upvalue| match upvalue {
                SsaUpvalue::Captured(var) => Some(*var),
                SsaUpvalue::Inherited(_) => None,
            }));
        } else if let SsaOp::CloseUpvalues { vars } = &inst.kind {
            shared.extend(vars.iter().copied());
        }
    }
    shared
}

fn needed_only_if_read(inst: &Inst, shared: &FxHashSet<SsaVar>) -> bool {
    if let SsaOp::StoreCaptured { var, .. } = &inst.kind {
        return !shared.contains(var);
    }
    inst.dest.is_some() && inst.kind.effects().removable && !faults_out_of_range(&inst.kind)
}

pub fn drop_unread_recoveries(func: &mut SsaFunc) {
    let shared = shared_with_closures(func);
    let mut origin = vec![None; func.values.len()];
    let mut demand = Demand {
        values: vec![false; func.values.len()],
        vars: FxHashSet::default(),
        pending: Vec::new(),
    };
    let mut incoming: Vec<Vec<Vec<Value>>> = vec![Vec::new(); func.blocks.len()];
    for (b, block) in func.blocks.iter().enumerate() {
        for (pos, param) in block.params.iter().enumerate() {
            origin[param.0 as usize] = Some(Origin::Param { block: b, pos });
        }
        for (index, inst) in block.insts.iter().enumerate() {
            if let Some(dest) = inst.dest {
                origin[dest.0 as usize] = Some(Origin::Inst { block: b, index });
            }
            if !needed_only_if_read(inst, &shared) {
                for used in crate::ssa::verify::inst_uses(&inst.kind) {
                    demand.need(used);
                }
            }
        }
        match &block.term {
            Terminator::Return(Some(value)) | Terminator::Throw(value) => demand.need(*value),
            Terminator::Branch { cond, .. } => demand.need(*cond),
            Terminator::Return(None) | Terminator::Jump { .. } | Terminator::Unreachable => {}
        }
        for (target, args) in crate::ssa::verify::out_edges(&block.term) {
            incoming[target.0 as usize].push(args.to_vec());
        }
    }

    while let Some(value) = demand.pending.pop() {
        match origin[value.0 as usize] {
            Some(Origin::Param { block, pos }) => {
                for args in &incoming[block] {
                    if let Some(arg) = args.get(pos) {
                        demand.need(*arg);
                    }
                }
            }
            Some(Origin::Inst { block, index }) => {
                let kind = &func.blocks[block].insts[index].kind;
                for used in crate::ssa::verify::inst_uses(kind) {
                    demand.need(used);
                }
                if let SsaOp::LoadCaptured { var } = kind
                    && demand.vars.insert(*var)
                {
                    for inst in func.blocks.iter().flat_map(|block| &block.insts) {
                        if let SsaOp::StoreCaptured { var: stored, value } = &inst.kind
                            && stored == var
                        {
                            demand.need(*value);
                        }
                    }
                }
            }
            None => {}
        }
    }

    for block in &mut func.blocks {
        block.insts.retain(|inst| {
            if !needed_only_if_read(inst, &shared) {
                return true;
            }
            if let SsaOp::StoreCaptured { var, .. } = &inst.kind {
                return demand.vars.contains(var);
            }
            inst.dest.is_some_and(|dest| demand.values[dest.0 as usize])
        });
    }
    for b in 0..func.blocks.len() {
        let id = BlockId(b as u32);
        if id == func.entry {
            continue;
        }
        for pos in (0..func.blocks[b].params.len()).rev() {
            let param = func.blocks[b].params[pos];
            if !demand.values[param.0 as usize] {
                remove_param(func, id, pos);
            }
        }
    }
}
