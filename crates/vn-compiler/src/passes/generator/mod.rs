mod demote;
mod params;
mod split;

use crate::ssa::ir::{Inst, SsaFunc, Value, ValueDef};
use vn_tir::BackendTy;
use vn_types::ssa::{generator_slot, SsaOp};

pub fn run(func: &mut SsaFunc) -> Result<u16, crate::OptError> {
    if !func.is_generator {
        return Ok(0);
    }
    crate::ssa::verify::recompute_preds(func);
    if !func.block(func.entry).preds.is_empty() {
        return Err(crate::OptError::Internal(
            "generator: the entry block is a jump target".to_owned(),
        ));
    }
    let frame = new_value(func, BackendTy::INT);
    let nparams = params::read_from_state(func, frame)?;
    let points = split::suspend_points(func)?;
    let survivors = split::values_live_across(func, &points);
    let size = u16::try_from(survivors.len())
        .ok()
        .and_then(|n| n.checked_add(generator_slot::FIRST_VALUE))
        .and_then(|n| n.checked_add(nparams))
        .ok_or(crate::OptError::Unsupported(
            "generator: too many values live across yield",
        ))?;

    let keeps_homes = !crate::ssa::suspend::captured_home_regs(func, 0).is_empty();
    let resumes = split::cut_at_yields(func, &points, frame, keeps_homes);
    let body = split::detach_entry(func);
    demote::run(func, frame, &survivors, nparams, body);
    split::dispatch(func, frame, body, &resumes);
    crate::ssa::verify::recompute_preds(func);
    Ok(size)
}

fn new_value(func: &mut SsaFunc, ty: BackendTy) -> Value {
    let value = Value(func.values.len() as u32);
    func.values.push(ValueDef {
        ty: ty.representation(),
    });
    value
}

fn inst(dest: Option<Value>, kind: SsaOp, line: u32, scope: u32) -> Inst {
    Inst {
        dest,
        kind,
        line,
        scope,
    }
}
