use std::collections::BTreeMap;

use super::{inst, new_value};
use crate::ssa::ir::{SsaFunc, SsaVar, Value};
use vn_types::ssa::{generator_slot, SsaOp};

pub(super) fn read_from_state(func: &mut SsaFunc, frame: Value) -> Result<u16, crate::OptError> {
    let params = func.block(func.entry).params.clone();
    let count = u16::try_from(params.len())
        .map_err(|_| crate::OptError::Unsupported("generator: too many parameters"))?;
    let captured = captured_params(func);
    let mut loads = Vec::with_capacity(params.len());
    let mut read: BTreeMap<Value, Value> = BTreeMap::new();
    for (index, (&param, slot)) in params.iter().zip(generator_slot::FIRST_VALUE..).enumerate() {
        let value = new_value(func, func.value_ty(param));
        read.insert(param, value);
        loads.push(inst(Some(value), SsaOp::GenLoad { frame, slot }, 0, 0));
        let var = SsaVar::Param(index as u32);
        if captured.contains(&var) {
            loads.push(inst(None, SsaOp::StoreCaptured { var, value }, 0, 0));
        }
    }
    for block in &mut func.blocks {
        let replace = |v: &mut Value| {
            if let Some(&loaded) = read.get(v) {
                *v = loaded;
            }
        };
        for current in &mut block.insts {
            current.kind.for_each_use_mut(replace);
        }
        block.term.for_each_use_mut(replace);
    }
    let entry = func.entry;
    func.block_mut(entry).insts.splice(0..0, loads);
    Ok(count)
}

fn captured_params(func: &SsaFunc) -> Vec<SsaVar> {
    let mut out = Vec::new();
    for current in func.blocks.iter().flat_map(|b| &b.insts) {
        if let SsaOp::LoadCaptured { var } | SsaOp::StoreCaptured { var, .. } = &current.kind {
            out.push(*var);
        } else if let SsaOp::CloseUpvalues { vars } = &current.kind {
            out.extend(vars.iter().copied());
        }
    }
    out
}
