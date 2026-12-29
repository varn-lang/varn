use rustc_hash::FxHashMap;
use vn_tir::{BackendTy, TyTable};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::{SsaOp, SsaUnOp};

use crate::ssa::dom::DomTree;
use crate::ssa::ir::{Inst, SsaFunc, Terminator, Value, ValueDef};

struct Proven {
    block: usize,
    value: Value,
    present: BackendTy,
}

pub fn run(func: &mut SsaFunc, types: &TyTable) {
    crate::ssa::verify::recompute_preds(func);
    let proven = proven_references(func, types);
    if proven.is_empty() {
        return;
    }
    let Ok(dom) = DomTree::compute(func) else {
        return;
    };
    for proof in proven {
        name_present(func, &dom, &proof);
    }
}

fn proven_references(func: &SsaFunc, types: &TyTable) -> Vec<Proven> {
    let mut tests: FxHashMap<Value, (Value, bool)> = FxHashMap::default();
    for inst in func.blocks.iter().flat_map(|block| &block.insts) {
        let Some(dest) = inst.dest else { continue };
        if let SsaOp::IsNull { operand } = &inst.kind {
            tests.insert(dest, (*operand, true));
        } else if let SsaOp::Unary {
            op: SsaUnOp::Not,
            operand,
        } = &inst.kind
            && let Some(&(value, null_when)) = tests.get(operand)
        {
            tests.insert(dest, (value, !null_when));
        }
    }
    let mut proven = Vec::new();
    for (at, block) in func.blocks.iter().enumerate() {
        let Terminator::Branch {
            cond,
            then_blk,
            else_blk,
            ..
        } = &block.term
        else {
            continue;
        };
        let Some(&(value, null_when)) = tests.get(cond) else {
            continue;
        };
        let target = if null_when { else_blk } else { then_blk };
        let only_way_in = matches!(func.block(*target).preds[..], [from] if from.0 as usize == at);
        let nullable = func.value_ty(value);
        let present = nullable.non_nullable(types);
        let is_reference = matches!(nullable, BackendTy::Nullable(_))
            && matches!(func.slot_of_ty(present), SlotKind::Ref | SlotKind::Str);
        if only_way_in && is_reference {
            proven.push(Proven {
                block: target.0 as usize,
                value,
                present,
            });
        }
    }
    proven
}

fn name_present(func: &mut SsaFunc, dom: &DomTree, proof: &Proven) {
    let present = Value(func.values.len() as u32);
    let mut opened = false;
    for (at, block) in func.blocks.iter_mut().enumerate() {
        if !dom.reachable(at) || !dom.dominates(proof.block, at) {
            continue;
        }
        for inst in &mut block.insts {
            if let Some(object) = opened_object(&mut inst.kind)
                && *object == proof.value
            {
                *object = present;
                opened = true;
            }
        }
    }
    if !opened {
        return;
    }
    func.values.push(ValueDef { ty: proof.present });
    let block = &mut func.blocks[proof.block];
    let (line, scope) = block
        .insts
        .first()
        .map_or((block.term_line, block.term_scope), |inst| {
            (inst.line, inst.scope)
        });
    block.insts.insert(
        0,
        Inst {
            dest: Some(present),
            kind: SsaOp::Cast {
                operand: proof.value,
            },
            line,
            scope,
        },
    );
}

fn opened_object(op: &mut SsaOp) -> Option<&mut Value> {
    if let SsaOp::GetFixedField { object, .. }
    | SsaOp::SetFixedField { object, .. }
    | SsaOp::ArrayGetIndex { object, .. }
    | SsaOp::ArraySetIndex { object, .. }
    | SsaOp::BytesGetIndex { object, .. }
    | SsaOp::BytesSetIndex { object, .. }
    | SsaOp::MapGetIndex { object, .. }
    | SsaOp::MapSetIndex { object, .. }
    | SsaOp::GetIndex { object, .. }
    | SsaOp::SetIndex { object, .. }
    | SsaOp::CallNativeOp { object, .. }
    | SsaOp::IntrinsicCall { object, .. } = op
    {
        return Some(object);
    }
    if let SsaOp::ArrayLength { operand }
    | SsaOp::StrLength { operand }
    | SsaOp::BytesLength { operand }
    | SsaOp::GetEnumTag { operand }
    | SsaOp::InstanceClass { operand } = op
    {
        return Some(operand);
    }
    if let SsaOp::MethodCall { recv, .. }
    | SsaOp::InvokeSlot { recv, .. }
    | SsaOp::InterfaceInvoke { recv, .. } = op
    {
        return Some(recv);
    }
    if let SsaOp::ArrayPush { array, .. } = op {
        return Some(array);
    }
    None
}
