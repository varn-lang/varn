use cranelift_codegen::cursor::{Cursor, FuncCursor};
use cranelift_codegen::ir::{types, Block, Function, Inst, InstBuilder, Opcode, Value};
use rustc_hash::FxHashMap;

pub(super) fn narrow(func: &mut Function) {
    let blocks: Vec<Block> = func.layout.blocks().collect();
    for block in blocks {
        keep_constants_near(func, block);
        if func.layout.is_cold(block) {
            detach_call_arguments(func, block);
        }
    }
}

fn keep_constants_near(func: &mut Function, block: Block) {
    let mut near: FxHashMap<Value, Value> = FxHashMap::default();
    let users: Vec<Inst> = func.layout.block_insts(block).collect();
    for user in users {
        let far: Vec<(Value, Inst)> = func
            .dfg
            .inst_values(user)
            .filter(|value| !near.contains_key(value))
            .filter_map(|value| Some((value, far_constant(func, value, block)?)))
            .collect();
        for (value, definition) in far {
            if near.contains_key(&value) {
                continue;
            }
            let copy = func.dfg.clone_inst(definition);
            func.layout.insert_inst(copy, user);
            near.insert(value, func.dfg.first_result(copy));
        }
        if !near.is_empty() {
            func.dfg
                .map_inst_values(user, |value| near.get(&value).copied().unwrap_or(value));
        }
    }
}

fn far_constant(func: &Function, value: Value, user: Block) -> Option<Inst> {
    let definition = func.dfg.value_def(value).inst()?;
    let elsewhere = func.layout.inst_block(definition) != Some(user);
    (elsewhere && is_constant(func, definition)).then_some(definition)
}

fn is_constant(func: &Function, inst: Inst) -> bool {
    let opcode = func.dfg.insts[inst].opcode();
    opcode == Opcode::Iconst
        || opcode == Opcode::F64const
        || opcode == Opcode::F32const
        || opcode == Opcode::SymbolValue
}

fn detach_call_arguments(func: &mut Function, block: Block) {
    let calls: Vec<Inst> = func
        .layout
        .block_insts(block)
        .filter(|&inst| func.dfg.insts[inst].opcode().is_call())
        .collect();
    for call in calls {
        let held: Vec<Value> = func
            .dfg
            .inst_args(call)
            .iter()
            .copied()
            .filter(|&value| func.dfg.value_type(value) == types::I64)
            .filter(|&value| {
                let definition = func.dfg.value_def(value).inst();
                !definition.is_some_and(|inst| is_constant(func, inst))
            })
            .collect();
        if held.is_empty() {
            continue;
        }
        let mut cursor = FuncCursor::new(func).at_inst(call);
        let zero = cursor.ins().iconst(types::I64, 0);
        let copies: FxHashMap<Value, Value> = held
            .into_iter()
            .map(|value| (value, cursor.ins().iadd(value, zero)))
            .collect();
        func.dfg
            .map_inst_values(call, |value| copies.get(&value).copied().unwrap_or(value));
    }
}
