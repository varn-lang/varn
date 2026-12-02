use super::{canonical, Solver};
use vn_core::OpCode;
use vn_types::bytecode::{layout, At, ConstKind, ImmKind, Operand};
use vn_types::chunk::{FunctionProto, Literal, PoolEntry};

impl Solver<'_> {
    pub(super) fn scan_function(&mut self, module: &str, proto: &FunctionProto) {
        let code = &proto.chunk.code;
        let constants = &proto.chunk.constants;
        let mut offset = 0;
        while offset < code.len() {
            let Some(lay) = layout(code, offset, constants) else {
                offset += 1;
                continue;
            };
            let mut global = None;
            let mut function = None;
            let mut module_spec = None;
            for operand in &lay.operands {
                match *operand {
                    Operand::Imm { at, kind } => {
                        if kind == ImmKind::GlobalSlot {
                            global = Some(at.read(code, offset) as u32);
                        }
                    }
                    Operand::Const { word, kind } => {
                        let index = At::Word(word).read(code, offset) as usize;
                        if kind == ConstKind::Function {
                            function = Some(index);
                        } else if kind == ConstKind::Module {
                            module_spec = Some(index);
                        }
                    }
                    Operand::Reg { .. }
                    | Operand::Run { .. }
                    | Operand::Fixed { .. }
                    | Operand::Jump { .. } => {}
                }
            }
            if let Some(g) = global
                && matches!(lay.op, OpCode::LoadGlobalIdx)
            {
                self.demand_global(module, g);
            }
            if matches!(
                lay.op,
                OpCode::LoadGlobal | OpCode::StoreGlobal | OpCode::DefineGlobal
            ) {
                self.demand_everything(module);
            }
            if let Some(k) = function
                && let Some(PoolEntry::Function(child)) = constants.get(k)
            {
                self.demand_function(module, std::rc::Rc::as_ptr(child));
            }
            if let Some(k) = module_spec
                && let Some(PoolEntry::Literal(Literal::Str(spec))) = constants.get(k)
            {
                let spec: &str = spec;
                self.demand_everything(&canonical(spec, &proto.chunk.source_file));
            }
            offset += lay.len;
        }
    }
}
