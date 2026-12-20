mod types;
mod views;

use crate::ssa::dom::DomTree;
use vn_types::mir::{MirBlock, MirProto};
use vn_types::ssa::{BlockId, SsaOp, SsaTerm, ValueId};

#[derive(Clone, Copy)]
struct Def {
    block: usize,
    order: usize,
}

pub(crate) fn verify(mir: &MirProto) -> Result<(), String> {
    let successors: Vec<Vec<usize>> = mir.blocks.iter().map(successors).collect();
    let blocks = mir.blocks.len();
    if mir.entry.0 as usize >= blocks {
        return Err(format!("entry b{} out of range", mir.entry.0));
    }
    if let Some(target) = successors.iter().flatten().find(|b| **b >= blocks) {
        return Err(format!("jump to out-of-range block b{target}"));
    }
    let defs = definitions(mir)?;
    let dom = DomTree::of_graph(&successors, mir.entry.0 as usize)
        .map_err(|error| format!("{error:?}"))?;
    let check = |value: ValueId, block: usize, order: usize| {
        let def = defs
            .get(value.0 as usize)
            .copied()
            .flatten()
            .ok_or_else(|| format!("use of undefined value v{} in b{block}", value.0))?;
        let dominates = if def.block == block {
            def.order < order
        } else {
            dom.reachable(block) && dom.dominates(def.block, block)
        };
        if dominates {
            Ok(())
        } else {
            Err(format!(
                "v{} does not dominate its use in b{block}",
                value.0
            ))
        }
    };
    for (b, block) in mir.blocks.iter().enumerate() {
        for (i, inst) in block.insts.iter().enumerate() {
            let mut outcome = Ok(());
            inst.op.for_each_use(|value| {
                outcome = std::mem::replace(&mut outcome, Ok(())).and(check(value, b, i + 1));
            });
            outcome?;
            for store in inst.dest.map_or(&[][..], |dest| mir.unwind_at(dest)) {
                check(store.object, b, i + 1)?;
                check(store.value, b, i + 1)?;
            }
            types::instruction(mir, inst)?;
        }
        let end = block.insts.len() + 1;
        match &block.term {
            SsaTerm::Return(value) => value.map_or(Ok(()), |value| check(value, b, end))?,
            SsaTerm::Throw(value) => check(*value, b, end)?,
            SsaTerm::Jump { args, .. } => {
                args.iter().try_for_each(|a| check(*a, b, end))?;
            }
            SsaTerm::Branch {
                cond,
                then_args,
                else_args,
                ..
            } => {
                check(*cond, b, end)?;
                then_args
                    .iter()
                    .chain(else_args)
                    .try_for_each(|a| check(*a, b, end))?;
            }
            SsaTerm::Unreachable => {}
        }
        for (target, args) in edges(&block.term) {
            let params = mir.block(target).params.len();
            if params != args {
                return Err(format!(
                    "edge b{b}->b{} carries {args} args for {params} params",
                    target.0
                ));
            }
        }
        types::terminator(mir, &block.term)?;
    }
    views::fresh_at_every_use(mir, &successors)
}

fn definitions(mir: &MirProto) -> Result<Vec<Option<Def>>, String> {
    let mut defs: Vec<Option<Def>> = vec![None; mir.values.len()];
    let mut define = |value: ValueId, def: Def| {
        let slot = defs
            .get_mut(value.0 as usize)
            .ok_or_else(|| format!("value v{} out of range", value.0))?;
        if slot.replace(def).is_some() {
            return Err(format!("value v{} defined more than once", value.0));
        }
        Ok(())
    };
    for (block, body) in mir.blocks.iter().enumerate() {
        for &param in &body.params {
            define(param, Def { block, order: 0 })?;
        }
        for (i, inst) in body.insts.iter().enumerate() {
            if let Some(dest) = inst.dest {
                define(
                    dest,
                    Def {
                        block,
                        order: i + 1,
                    },
                )?;
            }
        }
    }
    Ok(defs)
}

fn edges(term: &SsaTerm) -> Vec<(BlockId, usize)> {
    match term {
        SsaTerm::Jump { target, args } => vec![(*target, args.len())],
        SsaTerm::Branch {
            then_blk,
            then_args,
            else_blk,
            else_args,
            ..
        } => vec![(*then_blk, then_args.len()), (*else_blk, else_args.len())],
        SsaTerm::Return(_) | SsaTerm::Throw(_) | SsaTerm::Unreachable => Vec::new(),
    }
}

pub(super) fn successors(block: &MirBlock) -> Vec<usize> {
    let handlers = block.insts.iter().filter_map(|inst| {
        if let Some(SsaOp::Try { handler }) = inst.op.source() {
            Some(*handler)
        } else {
            None
        }
    });
    edges(&block.term)
        .into_iter()
        .map(|(target, _)| target)
        .chain(handlers)
        .map(|b| b.0 as usize)
        .collect()
}
