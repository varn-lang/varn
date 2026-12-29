use rustc_hash::FxHashMap;
use vn_core::{KindQuery, RuntimeKind, ValueForm};
use vn_types::mir::{FlowGraph, MirProto, MirTy};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::{SsaOp, SsaTerm, SsaUnOp, ValueId};

use super::facts::immediate_dominators;

#[derive(Clone, Copy)]
enum Proof {
    Present,
    Holds(SlotKind),
}

pub(super) fn certain(mir: &MirProto, graph: &FlowGraph) -> Vec<ValueId> {
    let proofs = proofs_by_block(mir, graph);
    if proofs.is_empty() {
        return Vec::new();
    }
    let idom = immediate_dominators(&graph.preds, &graph.rpo_pos, &graph.reached);
    let proven = |block: usize, operand: ValueId, dest: ValueId| {
        let mut at = block;
        loop {
            let here = proofs.get(&at).into_iter().flatten();
            if here
                .filter(|(value, _)| *value == operand)
                .any(|(_, proof)| settles(mir, operand, dest, *proof))
            {
                return true;
            }
            match idom[at] {
                Some(up) if up != at => at = up,
                Some(_) | None => return false,
            }
        }
    };
    let mut certain = Vec::new();
    for (index, block) in mir.blocks.iter().enumerate() {
        for inst in &block.insts {
            if let (Some(dest), Some(SsaOp::Cast { operand })) = (inst.def(), inst.op.source())
                && graph.reached[index]
                && proven(index, *operand, dest)
            {
                certain.push(dest);
            }
        }
    }
    certain
}

fn settles(mir: &MirProto, operand: ValueId, dest: ValueId, proof: Proof) -> bool {
    let wanted = mir.value_ty(dest);
    match proof {
        Proof::Holds(kind) => kind == wanted,
        Proof::Present => match mir.values[operand.0 as usize].ty {
            MirTy::Optional(kind) => kind == wanted,
            MirTy::Text { nullable: true } => wanted == SlotKind::Str,
            MirTy::Ref { nullable: true, .. } => wanted == SlotKind::Ref,
            MirTy::Int(_)
            | MirTy::Float(_)
            | MirTy::Bool
            | MirTy::Char
            | MirTy::Variant
            | MirTy::Text { nullable: false }
            | MirTy::Ref {
                nullable: false, ..
            }
            | MirTy::Boxed
            | MirTy::View(_) => false,
        },
    }
}

fn proofs_by_block(mir: &MirProto, graph: &FlowGraph) -> FxHashMap<usize, Vec<(ValueId, Proof)>> {
    let mut defs: FxHashMap<ValueId, &SsaOp> = FxHashMap::default();
    for inst in mir.blocks.iter().flat_map(|block| &block.insts) {
        if let (Some(dest), Some(op)) = (inst.def(), inst.op.source()) {
            defs.insert(dest, op);
        }
    }
    let mut proofs: FxHashMap<usize, Vec<(ValueId, Proof)>> = FxHashMap::default();
    for (index, block) in mir.blocks.iter().enumerate() {
        let SsaTerm::Branch {
            cond,
            then_blk,
            else_blk,
            ..
        } = &block.term
        else {
            continue;
        };
        let Some((when_true, value, proof)) = proof_of(&defs, *cond) else {
            continue;
        };
        let target = if when_true { then_blk } else { else_blk }.0 as usize;
        if graph.preds[target] == [index] {
            proofs.entry(target).or_default().push((value, proof));
        }
    }
    proofs
}

fn proof_of(defs: &FxHashMap<ValueId, &SsaOp>, cond: ValueId) -> Option<(bool, ValueId, Proof)> {
    let def = *defs.get(&cond)?;
    if let SsaOp::Unary {
        op: SsaUnOp::Not,
        operand,
    } = def
    {
        return proof_of(defs, *operand)
            .map(|(when_true, value, proof)| (!when_true, value, proof));
    }
    if let SsaOp::IsNull { operand } = def {
        return Some((false, *operand, Proof::Present));
    }
    if let SsaOp::KindTest { operand, kind } = def {
        return slot_of_query(*kind).map(|slot| (true, *operand, Proof::Holds(slot)));
    }
    None
}

fn slot_of_query(query: KindQuery) -> Option<SlotKind> {
    match query {
        KindQuery::Exactly(kind) => slot_of(kind),
        KindQuery::Form(form) => match form {
            ValueForm::Int => Some(SlotKind::Int),
            ValueForm::Float => Some(SlotKind::Float),
            ValueForm::Bool => Some(SlotKind::Bool),
            ValueForm::Char => Some(SlotKind::Char),
            ValueForm::U64 => Some(SlotKind::U64),
            ValueForm::F32 => Some(SlotKind::F32),
            ValueForm::PlainEnum => Some(SlotKind::Variant),
            ValueForm::Text => Some(SlotKind::Str),
            ValueForm::EnumCell
            | ValueForm::Instance
            | ValueForm::Array
            | ValueForm::Map
            | ValueForm::Set
            | ValueForm::Bytes
            | ValueForm::Decimal
            | ValueForm::BigInt => Some(SlotKind::Ref),
            ValueForm::Null => None,
        },
    }
}

fn slot_of(kind: RuntimeKind) -> Option<SlotKind> {
    match kind {
        RuntimeKind::Int => Some(SlotKind::Int),
        RuntimeKind::Float => Some(SlotKind::Float),
        RuntimeKind::Bool => Some(SlotKind::Bool),
        RuntimeKind::Char => Some(SlotKind::Char),
        RuntimeKind::Str => Some(SlotKind::Str),
        RuntimeKind::Null
        | RuntimeKind::BigInt
        | RuntimeKind::Decimal
        | RuntimeKind::Array
        | RuntimeKind::Map
        | RuntimeKind::Set
        | RuntimeKind::Tuple
        | RuntimeKind::Object
        | RuntimeKind::Class
        | RuntimeKind::Function
        | RuntimeKind::GeneratorCursor
        | RuntimeKind::Task
        | RuntimeKind::Range
        | RuntimeKind::Enum
        | RuntimeKind::Opaque
        | RuntimeKind::TaskHandle
        | RuntimeKind::Bytes
        | RuntimeKind::AsyncGeneratorCursor
        | RuntimeKind::U64
        | RuntimeKind::F32
        | RuntimeKind::I8
        | RuntimeKind::I16
        | RuntimeKind::I32
        | RuntimeKind::U8
        | RuntimeKind::U16
        | RuntimeKind::U32
        | RuntimeKind::Variant
        | RuntimeKind::Unique => None,
    }
}
