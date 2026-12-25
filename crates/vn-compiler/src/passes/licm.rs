use crate::ssa::ir::{BlockId, SsaFunc, Terminator};
use rustc_hash::FxHashSet;
use vn_core::op_id::KnownOp;
use vn_tir::BackendTy;
use vn_types::ssa::SsaOp;

pub fn run(func: &mut SsaFunc) -> bool {
    let n = func.blocks.len();
    if n < 2 {
        return false;
    }

    let Ok(dom) = crate::ssa::dom::DomTree::compute(func) else {
        return false;
    };
    let mut changed = false;

    let mut loops: rustc_hash::FxHashMap<BlockId, Vec<BlockId>> = rustc_hash::FxHashMap::default();
    for b in 0..n {
        for succ in successors(&func.blocks[b].term) {
            if dom.dominates(succ.0 as usize, b) {
                loops.entry(succ).or_default().push(BlockId(b as u32));
            }
        }
    }

    let mut headers: Vec<BlockId> = loops.keys().copied().collect();
    headers.sort_by_key(|h| h.0);
    for header in headers {
        let latches = &loops[&header];
        changed |= hoist_loop(func, latches, header);
    }

    changed
}

fn hoist_loop(func: &mut SsaFunc, latches: &[BlockId], header: BlockId) -> bool {
    let n = func.blocks.len();

    let mut in_loop = vec![false; n];
    in_loop[header.0 as usize] = true;
    let mut stack = latches.to_vec();
    while let Some(b) = stack.pop() {
        if in_loop[b.0 as usize] {
            continue;
        }
        in_loop[b.0 as usize] = true;
        for &p in &func.blocks[b.0 as usize].preds {
            stack.push(p);
        }
    }

    let entries: Vec<BlockId> = func.blocks[header.0 as usize]
        .preds
        .iter()
        .copied()
        .filter(|p| !in_loop[p.0 as usize])
        .collect();
    let [pre] = entries.as_slice() else {
        return false;
    };
    let pre = *pre;
    if !matches!(
        func.blocks[pre.0 as usize].term,
        Terminator::Jump { target, .. } if target == header
    ) {
        return false;
    }

    let mut def_in_loop = vec![false; func.values.len()];
    let mut facts = LoopFacts {
        globals_stable: true,
        memory_stable: true,
    };
    for (b, block) in func.blocks.iter().enumerate() {
        if !in_loop[b] {
            continue;
        }
        for &p in &block.params {
            def_in_loop[p.0 as usize] = true;
        }
        for inst in &block.insts {
            if let Some(d) = inst.dest {
                def_in_loop[d.0 as usize] = true;
            }
            if !inst.kind.effects().keeps_globals {
                facts.globals_stable = false;
            }
            if !inst.kind.effects().keeps_memory {
                facts.memory_stable = false;
            }
        }
    }

    let always_entered = always_entered(func, header);
    let mut changed = false;
    loop {
        let mut moved_any = false;
        let carried = carried_constants(func, &in_loop, &def_in_loop, &always_entered, facts);
        for (b, &is_in) in in_loop.iter().enumerate().take(n) {
            if !is_in || b == pre.0 as usize {
                continue;
            }
            let mut i = 0;
            while i < func.blocks[b].insts.len() {
                let inst = &func.blocks[b].insts[i];
                let movable = inst.dest.is_some_and(|d| carried.contains(&d.0))
                    || leaves_loop(func, &inst.kind, always_entered[b], facts)
                        && operands(&inst.kind)
                            .iter()
                            .all(|v| !def_in_loop[v.0 as usize]);
                if movable {
                    let inst = func.blocks[b].insts.remove(i);
                    if let Some(d) = inst.dest {
                        def_in_loop[d.0 as usize] = false;
                    }
                    func.blocks[pre.0 as usize].insts.push(inst);
                    moved_any = true;
                    changed = true;
                } else {
                    i += 1;
                }
            }
        }
        if !moved_any {
            break;
        }
    }
    changed
}

#[derive(Debug, Clone, Copy)]
struct LoopFacts {
    globals_stable: bool,

    memory_stable: bool,
}

fn leaves_loop(func: &SsaFunc, kind: &SsaOp, always_entered: bool, facts: LoopFacts) -> bool {
    hoistable(kind, facts) && (always_entered || reads_any_operand(func, kind))
}

fn carried_constants(
    func: &SsaFunc,
    in_loop: &[bool],
    def_in_loop: &[bool],
    always_entered: &[bool],
    facts: LoopFacts,
) -> FxHashSet<u32> {
    let looped = || {
        func.blocks
            .iter()
            .enumerate()
            .filter(|(b, _)| in_loop[*b])
            .flat_map(|(b, block)| block.insts.iter().map(move |inst| (b, inst)))
    };
    let constants: FxHashSet<u32> = looped()
        .filter(|(_, inst)| inst.kind.is_constant())
        .filter_map(|(_, inst)| inst.dest.map(|d| d.0))
        .collect();
    let mut carried = FxHashSet::default();
    for (b, inst) in looped() {
        if !leaves_loop(func, &inst.kind, always_entered[b], facts) {
            continue;
        }
        let inner: Vec<u32> = operands(&inst.kind)
            .iter()
            .map(|v| v.0)
            .filter(|v| def_in_loop[*v as usize])
            .collect();
        if inner.iter().all(|v| constants.contains(v)) {
            carried.extend(inner);
        }
    }
    carried
}

fn always_entered(func: &SsaFunc, header: BlockId) -> Vec<bool> {
    let mut entered = vec![false; func.blocks.len()];
    let mut at = header.0 as usize;
    while !entered[at] {
        entered[at] = true;
        let Terminator::Jump { target, .. } = func.blocks[at].term else {
            break;
        };
        at = target.0 as usize;
    }
    entered
}

fn reads_any_operand(func: &SsaFunc, kind: &SsaOp) -> bool {
    if let SsaOp::GetFixedField { .. } = kind {
        return false;
    }
    if let SsaOp::MapGetIndex { object, .. } = kind {
        return matches!(func.value_ty(*object), BackendTy::Map(..));
    }
    if let SsaOp::CallNativeOp { object, .. } = kind {
        return matches!(
            func.value_ty(*object),
            BackendTy::Map(..) | BackendTy::Set(_) | BackendTy::Array(_) | BackendTy::Str
        );
    }
    if let SsaOp::GetEnumTag { operand } | SsaOp::GetEnumName { operand } = kind {
        return matches!(func.value_ty(*operand), BackendTy::Enum(..));
    }
    if let SsaOp::StrLength { operand } = kind {
        return func.value_ty(*operand) == BackendTy::Str;
    }
    true
}

fn hoistable(kind: &SsaOp, facts: LoopFacts) -> bool {
    if let SsaOp::GetFixedField { .. } | SsaOp::MapGetIndex { .. } = kind {
        return facts.memory_stable;
    }
    if let SsaOp::CallNativeOp { op_id, .. } = kind {
        return facts.memory_stable && KnownOp::of_id(*op_id).is_some_and(KnownOp::only_reads);
    }
    if let SsaOp::Binary { op, .. } = kind {
        return matches!(
            op,
            vn_types::ssa::SsaBinOp::IntEq
                | vn_types::ssa::SsaBinOp::IntNe
                | vn_types::ssa::SsaBinOp::IntLt
                | vn_types::ssa::SsaBinOp::IntLe
                | vn_types::ssa::SsaBinOp::IntGt
                | vn_types::ssa::SsaBinOp::IntGe
                | vn_types::ssa::SsaBinOp::FloatAdd
                | vn_types::ssa::SsaBinOp::FloatSub
                | vn_types::ssa::SsaBinOp::FloatMul
                | vn_types::ssa::SsaBinOp::FloatEq
                | vn_types::ssa::SsaBinOp::FloatNe
                | vn_types::ssa::SsaBinOp::FloatLt
                | vn_types::ssa::SsaBinOp::FloatLe
                | vn_types::ssa::SsaBinOp::FloatGt
                | vn_types::ssa::SsaBinOp::FloatGe
        );
    }
    if let SsaOp::Unary { op, .. } = kind {
        return matches!(
            op,
            vn_types::ssa::SsaUnOp::NegFloat | vn_types::ssa::SsaUnOp::Not
        );
    }
    if let SsaOp::KindOf { .. } = kind {
        return true;
    }
    if let SsaOp::LoadGlobal(_) | SsaOp::LoadGlobalIdx(_) | SsaOp::LoadNativeGlobalIdx(_) = kind {
        return facts.globals_stable;
    }
    if let SsaOp::IsNull { .. }
    | SsaOp::TypeTest { .. }
    | SsaOp::IsArray { .. }
    | SsaOp::GetEnumTag { .. }
    | SsaOp::GetEnumName { .. }
    | SsaOp::StrLength { .. } = kind
    {
        return true;
    }
    if let SsaOp::MakeClosure { upvalues, .. } = kind {
        return upvalues.is_empty();
    }
    false
}

fn operands(kind: &SsaOp) -> Vec<crate::ssa::ir::Value> {
    crate::ssa::verify::inst_uses(kind)
}

fn successors(t: &Terminator) -> Vec<BlockId> {
    match t {
        Terminator::Jump { target, .. } => vec![*target],
        Terminator::Branch {
            then_blk, else_blk, ..
        } => vec![*then_blk, *else_blk],
        Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => Vec::new(),
    }
}
