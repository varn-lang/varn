use std::collections::BTreeMap;

use vn_types::mir::{MirOp, MirProto};
use vn_types::ssa::{SsaOp, ValueId};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Object {
    Global(u32),
    Value(ValueId),
}

pub(crate) fn forward_fields(mir: &mut MirProto) {
    let globals: BTreeMap<ValueId, u32> = mir
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .filter_map(|inst| match inst.op.source() {
            Some(SsaOp::LoadGlobalIdx(slot)) => inst.def().map(|dest| (dest, *slot)),
            Some(_) | None => None,
        })
        .collect();
    let object_of = |value: ValueId| {
        globals
            .get(&value)
            .map_or(Object::Value(value), |slot| Object::Global(*slot))
    };
    for block in 0..mir.blocks.len() {
        let mut known: BTreeMap<(Object, u16), ValueId> = BTreeMap::new();
        for index in 0..mir.blocks[block].insts.len() {
            let inst = &mir.blocks[block].insts[index];
            let dest = inst.def();
            if let Some(SsaOp::GetFixedField { object, slot, .. }) = inst.op.source() {
                let key = (object_of(*object), *slot);
                let Some(dest) = dest else {
                    continue;
                };
                match known.get(&key) {
                    Some(&value) if mir.value_ty(dest) == mir.value_ty(value) => {
                        mir.blocks[block].insts[index].op = MirOp::Forward { value };
                    }
                    Some(_) | None => {
                        known.insert(key, dest);
                    }
                }
            } else if let Some(SsaOp::SetFixedField {
                object,
                value,
                slot,
                ..
            }) = inst.op.source()
            {
                let written = *slot;
                known.retain(|key, _| key.1 != written);
                known.insert((object_of(*object), written), *value);
            } else if let Some(SsaOp::StoreGlobalIdx { slot, .. }) = inst.op.source() {
                let stored = Object::Global(*slot);
                known.retain(|key, _| key.0 != stored);
            } else if !mir.keeps_views(&inst.op) {
                known.clear();
            }
        }
    }
}
