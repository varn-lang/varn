use cranelift_codegen::ir::condcodes::{CondCode, IntCC};
use cranelift_codegen::ir::{Block, BlockArg, InstBuilder, InstructionData, Opcode, Value};
use cranelift_frontend::FunctionBuilder;

#[derive(Clone, Copy)]
pub(in crate::clif) struct Edge<'a> {
    pub to: Block,
    pub args: &'a [BlockArg],
    pub leaves_loop: bool,
}

pub(in crate::clif) fn branch(
    b: &mut FunctionBuilder,
    cond: Value,
    then_edge: Edge<'_>,
    else_edge: Edge<'_>,
) {
    let (cond, first, second) = if else_edge.leaves_loop && !then_edge.leaves_loop {
        (negated(b, cond), else_edge, then_edge)
    } else {
        (cond, then_edge, else_edge)
    };
    b.ins()
        .brif(cond, first.to, first.args, second.to, second.args);
}

fn negated(b: &mut FunctionBuilder, cond: Value) -> Value {
    let mut made_by = instruction(b, cond);
    if let Some(InstructionData::Unary {
        opcode: Opcode::Uextend,
        arg,
    }) = made_by
    {
        made_by = instruction(b, arg);
    }
    if let Some(InstructionData::IntCompare { cond, args, .. }) = made_by {
        return b.ins().icmp(cond.complement(), args[0], args[1]);
    }
    if let Some(InstructionData::FloatCompare { cond, args, .. }) = made_by {
        return b.ins().fcmp(cond.complement(), args[0], args[1]);
    }
    b.ins().icmp_imm_u(IntCC::Equal, cond, 0)
}

fn instruction(b: &FunctionBuilder, value: Value) -> Option<InstructionData> {
    let inst = b.func.dfg.value_def(value).inst()?;
    Some(b.func.dfg.insts[inst])
}
