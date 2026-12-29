pub mod algebraic;
pub mod await_split;
pub mod cfg;
pub mod const_fold;
mod const_fold_values;
pub mod cse;
pub mod dce;
pub mod escape;
pub mod fixed_fields;
pub mod generator;
pub mod licm;
pub mod monomorphize;
pub mod present_values;
mod promote_captured;
pub mod redundant_guards;
pub mod text_accumulators;
pub mod thread_branches;
pub mod thread_variants;

use crate::ssa::ir::SsaFunc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Homes {
    Observed,
    OnlyShared,
}

pub fn optimize(func: &mut SsaFunc, homes: Homes) -> Result<(), crate::OptError> {
    let mut iterations = 0;
    loop {
        let mut changed = false;

        changed |= const_fold::run(func);

        changed |= redundant_guards::run(func);

        changed |= monomorphize::run(func);

        changed |= algebraic::run(func);

        changed |= cse::run(func);

        changed |= fixed_fields::run(func);

        changed |= escape::run(func);

        changed |= licm::run(func);

        changed |= dce::run(func);

        changed |= thread_branches::run(func);

        changed |= cfg::simplify_and_compact(func)?;

        changed |= thread_variants::run(func);

        if homes == Homes::OnlyShared {
            changed |= promote_captured::run(func);
        }

        if !changed || iterations >= 100 {
            break;
        }
        iterations += 1;
    }

    crate::ssa::verify::recompute_preds(func);
    if cse::run_global(func) {
        dce::run(func);
    }
    Ok(())
}
