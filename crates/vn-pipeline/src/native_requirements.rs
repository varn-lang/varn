use std::collections::{BTreeMap, BTreeSet};
use vn_core::OpCode;
use vn_modules::provider::StdlibProvider;
use vn_types::bytecode::disasm::instructions;
use vn_types::chunk::{Literal, PoolEntry};
use vn_types::FunctionProto;

pub(crate) fn required_native_modules(
    modules: &BTreeMap<String, FunctionProto>,
    provider: Option<&dyn StdlibProvider>,
) -> Vec<String> {
    let mut required = BTreeSet::new();
    for proto in modules.values() {
        collect(proto, provider, &mut required);
    }
    required.into_iter().collect()
}

fn collect(
    proto: &FunctionProto,
    provider: Option<&dyn StdlibProvider>,
    required: &mut BTreeSet<String>,
) {
    let constants = &proto.chunk.constants;
    for instr in instructions(&proto.chunk) {
        let Some(op) = instr.op else { continue };
        match op {
            OpCode::LoadModule => {
                for &index in &instr.constants {
                    if let Some(PoolEntry::Literal(Literal::Str(spec))) = constants.get(index) {
                        let spec: &str = spec;
                        if matches!(
                            vn_core::ModuleId::from_canonical_str(spec),
                            vn_core::ModuleId::Runtime(_)
                        ) {
                            required.insert(spec.to_owned());
                        }
                    }
                }
            }
            OpCode::CallNativeOp => {
                let module = instr
                    .constants
                    .iter()
                    .find_map(|&index| match constants.get(index) {
                        Some(PoolEntry::Literal(Literal::Int(id))) => {
                            provider?.native_op_module(*id as u64)
                        }
                        _ => None,
                    });
                if let Some(module) = module
                    && module != vn_core::op_id::CORE_MODULE
                {
                    required.insert(module.to_owned());
                }
            }
            _ => {}
        }
    }
    for entry in constants {
        if let PoolEntry::Function(nested) = entry {
            collect(nested, provider, required);
        }
    }
}
