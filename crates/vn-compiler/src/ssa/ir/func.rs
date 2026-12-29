use super::control::Terminator;
use super::ids::{BlockId, Value};
use std::sync::Arc;
use vn_tir::BackendTy;
use vn_types::ssa::SsaOp;

#[derive(Debug)]
pub struct SsaFunc {
    pub name: Arc<str>,

    pub entry: BlockId,
    pub blocks: Vec<Block>,

    pub values: Vec<super::ids::ValueDef>,

    pub is_async: bool,

    pub is_generator: bool,

    pub inline_scopes: Vec<vn_types::chunk::InlineScope>,

    pub call_shapes: Vec<vn_types::mir::CallShape>,

    pub plain_enums: std::sync::Arc<rustc_hash::FxHashSet<u32>>,

    pub rebound_globals: std::sync::Arc<rustc_hash::FxHashSet<u32>>,

    pub unit_variants: std::sync::Arc<rustc_hash::FxHashMap<u32, i64>>,
}

impl SsaFunc {
    pub fn may_rebind(&self, op: &vn_types::ssa::SsaOp, slot: u32) -> bool {
        if let vn_types::ssa::SsaOp::StoreGlobalIdx { slot: stored, .. } = op {
            return *stored == slot;
        }
        let effects = op.effects();
        effects.suspends || (!effects.keeps_globals && self.rebound_globals.contains(&slot))
    }

    #[inline]
    pub fn block(&self, id: BlockId) -> &Block {
        &self.blocks[id.0 as usize]
    }

    #[inline]
    pub fn block_mut(&mut self, id: BlockId) -> &mut Block {
        &mut self.blocks[id.0 as usize]
    }

    #[inline]
    pub fn alloc_block(&mut self) -> BlockId {
        let id = BlockId(self.blocks.len() as u32);
        self.blocks.push(Block {
            params: Vec::new(),
            insts: Vec::new(),
            term: Terminator::Unreachable,
            term_line: 0,
            term_scope: 0,
            cold: false,
            preds: Vec::new(),
        });
        id
    }

    pub fn catch_value(&self, handler: BlockId) -> Option<Value> {
        self.block(handler)
            .insts
            .iter()
            .find(|inst| matches!(inst.kind, SsaOp::CatchParam))
            .and_then(|inst| inst.dest)
    }

    pub fn value_ty(&self, v: Value) -> BackendTy {
        self.values[v.0 as usize].ty
    }

    pub fn slot_of_ty(&self, ty: BackendTy) -> vn_types::register_meta::SlotKind {
        crate::ssa::emit::slot_kind_of(ty, |id| self.plain_enums.contains(&id.0))
    }

    pub fn slot_of(&self, v: Value) -> vn_types::register_meta::SlotKind {
        self.slot_of_ty(self.value_ty(v))
    }

    pub fn replace_uses_batch(&mut self, replacements: &rustc_hash::FxHashMap<Value, Value>) {
        if replacements.is_empty() {
            return;
        }
        let mut sub = |v: &mut Value| {
            while let Some(&next) = replacements.get(v) {
                *v = next;
            }
        };
        for block in &mut self.blocks {
            for inst in &mut block.insts {
                inst.kind.for_each_use_mut(&mut sub);
            }
            block.term.for_each_use_mut(&mut sub);
        }
    }

    pub fn replace_uses_with_map(&mut self, map: &rustc_hash::FxHashMap<Value, Value>) -> bool {
        if map.is_empty() {
            return false;
        }
        let mut changed = false;
        let mut sub = |v: &mut Value| {
            let mut hops = 0;
            while let Some(&next) = map.get(v) {
                if next == *v || hops > map.len() {
                    break;
                }
                *v = next;
                changed = true;
                hops += 1;
            }
        };
        for block in &mut self.blocks {
            for inst in &mut block.insts {
                inst.kind.for_each_use_mut(&mut sub);
            }
            block.term.for_each_use_mut(&mut sub);
        }
        changed
    }

    pub fn replace_all_uses(&mut self, old: Value, new: Value) {
        let mut sub = |v: &mut Value| {
            if *v == old {
                *v = new;
            }
        };
        for block in &mut self.blocks {
            for inst in &mut block.insts {
                inst.kind.for_each_use_mut(&mut sub);
            }
            block.term.for_each_use_mut(&mut sub);
        }
    }
}

#[derive(Debug)]
pub struct Block {
    pub params: Vec<Value>,
    pub insts: Vec<Inst>,
    pub term: Terminator,
    pub term_line: u32,
    pub term_scope: u32,
    pub cold: bool,

    pub preds: Vec<BlockId>,
}

#[derive(Debug, Clone)]
pub struct Inst {
    pub dest: Option<Value>,
    pub kind: SsaOp,
    pub line: u32,
    pub scope: u32,
}
