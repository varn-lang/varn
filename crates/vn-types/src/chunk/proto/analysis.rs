use vn_core::OpCode;

use super::definition::FunctionProto;
use crate::register_meta::SlotKind;

impl FunctionProto {
    pub fn entry_kinds(&self) -> &[SlotKind] {
        if self.is_generator {
            &[]
        } else {
            &self.param_kinds
        }
    }

    pub fn has_rest(&self) -> bool {
        self.rest.is_some()
    }

    pub fn rest_register(&self) -> usize {
        self.arity.saturating_sub(1 + usize::from(self.type_args))
    }

    pub fn type_args_register(&self) -> Option<usize> {
        self.type_args.then(|| self.arity.saturating_sub(1))
    }

    pub fn loops_enter_mid_run(&self) -> bool {
        self.mir.get().is_some()
    }

    pub fn has_backedge(&self) -> bool {
        match self.backedge_memo.get() {
            1 => return true,
            2 => return false,
            _ => {}
        }
        let code = &self.chunk.code;
        let mut ip = 0;
        let mut found = false;
        while ip < code.len() {
            let Some(info) = crate::bytecode::decode(code, ip, &self.chunk.constants) else {
                found = true;
                break;
            };
            if OpCode::from_u16(code[ip]) == Some(OpCode::Loop) {
                found = true;
                break;
            }
            ip += info.len.max(1);
        }
        self.backedge_memo.set(if found { 1 } else { 2 });
        found
    }
}
