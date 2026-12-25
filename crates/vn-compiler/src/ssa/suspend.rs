use super::emit::var_reg;
use super::ir::{SsaFunc, SsaVar};
use super::ir::{Terminator, Value};
use super::liveness::Liveness;
use vn_tir::BackendTy;
use vn_types::chunk::SuspendLive;
use vn_types::ssa::SsaOp;

pub fn suspend_live_regs(
    ssa: &SsaFunc,
    reg: &[u8],
    inst_next: &[Vec<usize>],
    nparams: usize,
) -> Vec<SuspendLive> {
    let lv = Liveness::analyze(ssa);
    let homes = captured_home_regs(ssa, nparams);
    let mut table = Vec::new();
    for (b, block) in ssa.blocks.iter().enumerate() {
        for (i, inst) in block.insts.iter().enumerate() {
            if !matches!(&inst.kind, SsaOp::Await { .. }) {
                continue;
            }
            let live = lv.live_after(ssa, b, i);
            let mut regs: Vec<u16> = Vec::with_capacity(live.len());
            let mut ok = true;
            for v in &live {
                match reg.get(v.0 as usize) {
                    Some(&r) => regs.push(r as u16),
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            regs.push(0);
            regs.extend(homes.iter().copied());
            let ip = inst_next
                .get(b)
                .and_then(|row| row.get(i))
                .copied()
                .unwrap_or(usize::MAX);
            let Ok(resume_ip) = u32::try_from(ip) else {
                continue;
            };
            if resume_ip == u32::MAX {
                continue;
            }
            regs.sort_unstable();
            regs.dedup();
            table.push(SuspendLive {
                resume_ip,
                regs,
                returns_awaited: i + 1 == block.insts.len()
                    && returns_awaited(ssa, &block.term, inst.dest),
            });
        }
    }
    table.sort_by_key(|at| at.resume_ip);
    table
}

fn returns_awaited(ssa: &SsaFunc, after: &Terminator, awaited: Option<Value>) -> bool {
    let (Terminator::Jump { target, .. }, Some(awaited)) = (after, awaited) else {
        return false;
    };
    let rest = &ssa.blocks[target.0 as usize];
    if !rest.insts.is_empty() || !rest.params.is_empty() {
        return false;
    }
    match &rest.term {
        Terminator::Return(Some(value)) => *value == awaited,
        Terminator::Return(None) => ssa.value_ty(awaited) == BackendTy::Void,
        Terminator::Jump { .. }
        | Terminator::Branch { .. }
        | Terminator::Throw(_)
        | Terminator::Unreachable => false,
    }
}

pub(crate) fn captured_home_regs(ssa: &SsaFunc, nparams: usize) -> Vec<u16> {
    let mut vars: Vec<SsaVar> = Vec::new();
    let mut note = |v: SsaVar| {
        if !vars.contains(&v) {
            vars.push(v);
        }
    };
    for block in &ssa.blocks {
        for inst in &block.insts {
            if let SsaOp::LoadCaptured { var } | SsaOp::StoreCaptured { var, .. } = &inst.kind {
                note(*var);
            } else if let SsaOp::CloseUpvalues { vars } = &inst.kind {
                for v in vars {
                    note(*v);
                }
            }
        }
    }
    vars.into_iter()
        .map(|v| var_reg(v, nparams) as u16)
        .collect()
}
