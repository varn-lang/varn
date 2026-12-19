use super::cfg::normal_succs;
use vn_types::mir::MirProto;

pub(super) fn block_exit(mir: &MirProto, entry: &[usize], b: usize) -> Option<Vec<usize>> {
    let mut stack = entry.to_vec();
    for inst in &mir.blocks[b].insts {
        replay_try_inst(mir, &mut stack, inst)?;
    }
    Some(stack)
}

pub(super) fn stack_before_try(
    mir: &MirProto,
    entry: &[usize],
    b: usize,
    try_idx: usize,
) -> Option<Vec<usize>> {
    let mut stack = entry.to_vec();
    for (i, inst) in mir.blocks[b].insts.iter().enumerate() {
        if i == try_idx {
            return Some(stack);
        }
        replay_try_inst(mir, &mut stack, inst)?;
    }
    None
}

fn replay_try_inst(
    mir: &MirProto,
    stack: &mut Vec<usize>,
    inst: &vn_types::mir::MirInst,
) -> Option<()> {
    if let Some(vn_types::ssa::SsaOp::Try { .. }) = inst.op.source() {
        let e = mir.catch_at(inst.try_landing()?.ip as usize)?;
        stack.push(e.block.0 as usize);
    } else if matches!(inst.op.source(), Some(vn_types::ssa::SsaOp::PopTry)) {
        stack.pop()?;
    }
    Some(())
}

pub(super) fn try_entry_stacks(
    mir: &MirProto,
    rpo: &[usize],
    reached: &[bool],
) -> Option<Vec<Vec<usize>>> {
    let n = mir.blocks.len();
    let mut entry: Vec<Option<Vec<usize>>> = vec![None; n];
    entry[mir.entry.0 as usize] = Some(Vec::new());
    for _ in 0..n + 2 {
        let mut changed = false;
        for &b in rpo {
            if !reached[b] {
                continue;
            }
            let Some(cur) = entry[b].clone() else {
                continue;
            };
            for (ti, inst) in mir.blocks[b].insts.iter().enumerate() {
                if let Some(landing) = inst.try_landing() {
                    let e = mir.catch_at(landing.ip as usize)?;
                    let h = e.block.0 as usize;
                    if h >= n {
                        return None;
                    }
                    let outer = stack_before_try(mir, &cur, b, ti)?;
                    match &entry[h] {
                        None => {
                            entry[h] = Some(outer);
                            changed = true;
                        }
                        Some(prev) if *prev != outer => return None,
                        _ => {}
                    }
                }
            }
            let exit = block_exit(mir, &cur, b)?;
            for s in normal_succs(mir, b) {
                if s >= n || !reached[s] {
                    continue;
                }
                match &entry[s] {
                    None => {
                        entry[s] = Some(exit.clone());
                        changed = true;
                    }
                    Some(prev) if *prev != exit => return None,
                    _ => {}
                }
            }
        }
        if !changed {
            let mut out = Vec::with_capacity(n);
            for (i, e) in entry.into_iter().enumerate() {
                if reached[i] {
                    out.push(e?);
                } else {
                    out.push(Vec::new());
                }
            }
            return Some(out);
        }
    }
    None
}
