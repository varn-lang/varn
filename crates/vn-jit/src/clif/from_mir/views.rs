use std::collections::BTreeMap;

use cranelift_codegen::ir::types;
use cranelift_frontend::{FunctionBuilder, Variable};
use vn_types::mir::{MirOp, MirProto};
use vn_types::ssa::ValueId;

#[derive(Clone, Copy)]
pub(crate) struct ElementView {
    pub data: Variable,
    pub len: Variable,
    pub disc: Variable,
}

pub(crate) struct Views {
    elements: BTreeMap<ValueId, ElementView>,
}

impl Views {
    pub(super) fn declare(b: &mut FunctionBuilder, mir: &MirProto) -> Self {
        let mut elements = BTreeMap::new();
        for inst in mir.blocks.iter().flat_map(|blk| &blk.insts) {
            if let (Some(d), MirOp::ArrayView { .. }) = (inst.def(), &inst.op) {
                elements.insert(
                    d,
                    ElementView {
                        data: b.declare_var(types::I64),
                        len: b.declare_var(types::I64),
                        disc: b.declare_var(types::I64),
                    },
                );
            }
        }
        Views { elements }
    }

    pub(super) fn element(&self, view: ValueId) -> Option<ElementView> {
        self.elements.get(&view).copied()
    }
}
