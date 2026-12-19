use std::collections::{BTreeMap, BTreeSet};

use cranelift_codegen::ir::{types, InstBuilder};
use cranelift_frontend::{FunctionBuilder, Variable};
use vn_types::mir::{MirOp, MirProto};
use vn_types::ssa::{SsaOp, ValueId};

#[derive(Clone, Copy)]
pub(crate) struct ElementView {
    pub data: Variable,
    pub len: Variable,
    pub disc: Variable,
}

pub(crate) struct Views {
    elements: BTreeMap<ValueId, ElementView>,
    instance_by_canon: BTreeMap<u32, Variable>,
    global_src: BTreeMap<ValueId, u32>,
    this_values: BTreeSet<ValueId>,
}

pub(crate) const GLOBAL_CANON_BIT: u32 = 0x8000_0000;
pub(crate) const THIS_CANON: u32 = 0x4000_0000;

pub(super) fn global_sources(mir: &MirProto) -> BTreeMap<ValueId, u32> {
    let mut sources = BTreeMap::new();
    for inst in mir.blocks.iter().flat_map(|blk| &blk.insts) {
        if let (Some(d), Some(SsaOp::LoadGlobalIdx(slot))) = (inst.def(), inst.op.source()) {
            sources.insert(d, *slot);
        }
    }
    sources
}

impl Views {
    pub(super) fn declare(b: &mut FunctionBuilder, mir: &MirProto) -> Self {
        let mut this_values = BTreeSet::new();
        let mut elements = BTreeMap::new();
        for inst in mir.blocks.iter().flat_map(|blk| &blk.insts) {
            if let (Some(d), Some(SsaOp::This)) = (inst.def(), inst.op.source()) {
                this_values.insert(d);
            }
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
        let mut views = Views {
            elements,
            instance_by_canon: BTreeMap::new(),
            global_src: global_sources(mir),
            this_values,
        };
        for inst in mir.blocks.iter().flat_map(|blk| &blk.insts) {
            if let Some(SsaOp::GetFixedField { object, .. } | SsaOp::SetFixedField { object, .. }) =
                inst.op.source()
            {
                let canon = views.canon(*object);
                views
                    .instance_by_canon
                    .entry(canon)
                    .or_insert_with(|| b.declare_var(types::I64));
            }
        }
        views.clear_all_instances(b);
        views
    }

    pub(crate) fn canon(&self, object: ValueId) -> u32 {
        if self.this_values.contains(&object) {
            return THIS_CANON;
        }
        self.global_src
            .get(&object)
            .map(|s| GLOBAL_CANON_BIT | s)
            .unwrap_or(object.0)
    }

    pub(super) fn element(&self, view: ValueId) -> Option<ElementView> {
        self.elements.get(&view).copied()
    }

    pub(crate) fn instance_var(&self, canon: u32) -> Option<Variable> {
        self.instance_by_canon.get(&canon).copied()
    }

    pub(super) fn invalidate_global(&self, b: &mut FunctionBuilder, slot: u32) {
        let c = GLOBAL_CANON_BIT | slot;
        if let Some(v) = self.instance_by_canon.get(&c) {
            let zero = b.ins().iconst(types::I64, 0);
            b.def_var(*v, zero);
        }
    }

    fn clear_all_instances(&self, b: &mut FunctionBuilder) {
        let zero = b.ins().iconst(types::I64, 0);
        for var in self.instance_by_canon.values() {
            b.def_var(*var, zero);
        }
    }

    pub(super) fn clear_instances(&self, b: &mut FunctionBuilder) {
        let zero = b.ins().iconst(types::I64, 0);
        for (canon, var) in &self.instance_by_canon {
            if canon & GLOBAL_CANON_BIT != 0 {
                b.def_var(*var, zero);
            }
        }
    }

    pub(super) fn forget_instance(&self, b: &mut FunctionBuilder, value: ValueId) {
        if let Some(var) = self.instance_by_canon.get(&value.0) {
            let zero = b.ins().iconst(types::I64, 0);
            b.def_var(*var, zero);
        }
    }
}
