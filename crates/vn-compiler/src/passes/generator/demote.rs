use std::collections::{BTreeMap, BTreeSet};

use super::{inst, new_value};
use crate::ssa::ir::{BlockId, Inst, SsaFunc, Value};
use vn_types::ssa::{generator_slot, SsaOp};

struct Slots {
    frame: Value,
    of: BTreeMap<Value, u16>,
    home: BTreeMap<Value, usize>,
}

pub(super) fn run(
    func: &mut SsaFunc,
    frame: Value,
    survivors: &BTreeSet<Value>,
    nparams: u16,
    body: BlockId,
) {
    if survivors.is_empty() {
        return;
    }
    let slots = Slots {
        frame,
        of: survivors
            .iter()
            .zip(generator_slot::FIRST_VALUE + nparams..)
            .map(|(&v, slot)| (v, slot))
            .collect(),
        home: definition_blocks(func, survivors),
    };
    let entry_params = func.block(func.entry).params.clone();
    for b in 0..func.blocks.len() {
        let params = if b == body.0 as usize {
            entry_params.clone()
        } else if b == func.entry.0 as usize {
            Vec::new()
        } else {
            func.blocks[b].params.clone()
        };
        rewrite_block(func, &slots, b, &params);
    }
}

fn definition_blocks(func: &SsaFunc, survivors: &BTreeSet<Value>) -> BTreeMap<Value, usize> {
    let mut out = BTreeMap::new();
    for (b, block) in func.blocks.iter().enumerate() {
        let defined = block
            .params
            .iter()
            .copied()
            .chain(block.insts.iter().filter_map(|i| i.dest));
        for value in defined.filter(|v| survivors.contains(v)) {
            out.insert(value, b);
        }
    }
    out
}

fn rewrite_block(func: &mut SsaFunc, slots: &Slots, b: usize, params: &[Value]) {
    let original = std::mem::take(&mut func.blocks[b].insts);
    let mut out: Vec<Inst> = Vec::with_capacity(original.len());
    for &param in params {
        if let Some(&slot) = slots.of.get(&param) {
            out.push(store(slots.frame, slot, param, 0, 0));
        }
    }
    let mut loaded: BTreeMap<Value, Value> = BTreeMap::new();
    for mut current in original {
        let mut used = Vec::new();
        current.kind.for_each_use(|v| used.push(v));
        load_missing(
            func,
            slots,
            b,
            &used,
            (current.line, current.scope),
            &mut loaded,
            &mut out,
        );
        current.kind.for_each_use_mut(|v| {
            if let Some(&reloaded) = loaded.get(v) {
                *v = reloaded;
            }
        });
        let defined = current.dest;
        let (line, scope) = (current.line, current.scope);
        out.push(current);
        if let Some(value) = defined
            && let Some(&slot) = slots.of.get(&value)
        {
            out.push(store(slots.frame, slot, value, line, scope));
        }
    }
    let mut used = Vec::new();
    func.blocks[b].term.for_each_use(|v| used.push(v));
    let at = (func.blocks[b].term_line, func.blocks[b].term_scope);
    load_missing(func, slots, b, &used, at, &mut loaded, &mut out);
    func.blocks[b].term.for_each_use_mut(|v| {
        if let Some(&reloaded) = loaded.get(v) {
            *v = reloaded;
        }
    });
    func.blocks[b].insts = out;
}

fn load_missing(
    func: &mut SsaFunc,
    slots: &Slots,
    block: usize,
    used: &[Value],
    (line, scope): (u32, u32),
    loaded: &mut BTreeMap<Value, Value>,
    out: &mut Vec<Inst>,
) {
    for &value in used {
        let Some(&slot) = slots.of.get(&value) else {
            continue;
        };
        if slots.home.get(&value) == Some(&block) || loaded.contains_key(&value) {
            continue;
        }
        let ty = func.value_ty(value);
        let reloaded = new_value(func, ty);
        out.push(inst(
            Some(reloaded),
            SsaOp::GenLoad {
                frame: slots.frame,
                slot,
            },
            line,
            scope,
        ));
        loaded.insert(value, reloaded);
    }
}

fn store(frame: Value, slot: u16, value: Value, line: u32, scope: u32) -> Inst {
    inst(None, SsaOp::GenStore { frame, slot, value }, line, scope)
}
