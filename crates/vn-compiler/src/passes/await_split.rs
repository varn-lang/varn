use crate::ssa::ir::{BlockId, SsaFunc, Terminator};
use vn_types::ssa::SsaOp;

pub fn run(func: &mut SsaFunc) -> Result<(), crate::OptError> {
    if !func.is_async {
        return Ok(());
    }
    let mut b = 0;
    while b < func.blocks.len() {
        let first = func.blocks[b]
            .insts
            .iter()
            .position(|inst| matches!(inst.kind, SsaOp::Await { .. }));
        if let Some(at) = first {
            split_after(func, BlockId(b as u32), at);
        }
        b += 1;
    }
    crate::ssa::verify::recompute_preds(func);
    Ok(())
}

fn split_after(func: &mut SsaFunc, block: BlockId, at: usize) {
    let rest = func.alloc_block();
    let source = func.block_mut(block);
    let suffix = source.insts.split_off(at + 1);
    let term = std::mem::replace(
        &mut source.term,
        Terminator::Jump {
            target: rest,
            args: Vec::new(),
        },
    );
    let (line, scope) = (source.term_line, source.term_scope);
    let target = func.block_mut(rest);
    target.insts = suffix;
    target.term = term;
    target.term_line = line;
    target.term_scope = scope;
}
