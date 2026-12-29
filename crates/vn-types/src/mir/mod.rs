use serde::{Deserialize, Serialize};

use crate::register_meta::{SlotClass, SlotKind};
use crate::ssa::{BlockId, SsaOp, SsaTerm, SsaVar, ValueId};

mod graph;
mod op;
mod portable;
mod ty;

pub use graph::{loop_body, FlowGraph, LoopBody};
pub use op::{MirOp, TextRead, ViewKind};
pub use portable::PortableMir;
pub use ty::{HeldElements, MirTy, RefShape};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirValue {
    pub ty: MirTy,
}

impl MirValue {
    #[inline]
    pub fn class(&self) -> SlotClass {
        SlotClass::of_kind(self.ty.slot_kind())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MirBlock {
    pub params: Vec<ValueId>,
    pub insts: Vec<MirInst>,
    pub term: SsaTerm,
    pub cold: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MirInst {
    pub dest: Option<ValueId>,
    pub op: MirOp,
    pub line: u32,
    pub ip: u32,
    pub cache: Option<u16>,
    pub resume: Option<MirResume>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MirResume {
    pub ip: u32,
    pub live: Vec<ValueId>,
}

impl MirInst {
    pub fn def(&self) -> Option<ValueId> {
        self.dest
    }

    pub fn cache_slot(&self) -> Result<u16, String> {
        self.cache
            .ok_or_else(|| format!("ssa: {:?} has no cache slot", self.op))
    }

    pub fn resume_point(&self) -> Result<&MirResume, String> {
        self.resume
            .as_ref()
            .ok_or_else(|| format!("ssa: {:?} has no resume point", self.op))
    }

    pub fn try_landing(&self) -> Option<&MirResume> {
        if matches!(self.op, MirOp::Source(SsaOp::Try { .. })) {
            self.resume.as_ref()
        } else {
            None
        }
    }

    pub fn for_each_use(&self, mut f: impl FnMut(ValueId)) {
        self.op.for_each_use(&mut f);
        if let Some(resume) = &self.resume {
            resume.live.iter().for_each(|v| f(*v));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MirProto {
    pub name: std::sync::Arc<str>,
    pub nparams: u32,
    pub entry: BlockId,
    pub blocks: Vec<MirBlock>,
    pub values: Vec<MirValue>,
    pub regs: Vec<u32>,
    pub register_count: u16,
    pub has_this: bool,

    pub captured: Vec<(SsaVar, u32)>,

    pub secondary_entries: Vec<MirSecondaryEntry>,

    pub call_shapes: Vec<CallShape>,

    pub call_sites: Vec<(u32, u32)>,

    pub closure_sites: Vec<(u32, u32)>,

    pub hoisted: Vec<ValueId>,

    pub facts: ArithFacts,

    pub unwinds: Vec<Unwind>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unwind {
    pub at: ValueId,
    pub stores: Vec<FieldStore>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldStore {
    pub object: ValueId,
    pub value: ValueId,
    pub slot: u16,
    pub offset: u32,
    pub access: vn_core::FieldAccess,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ArithFacts {
    pub no_overflow: Vec<ValueId>,
    pub in_range: Vec<ValueId>,
    pub certain_casts: Vec<ValueId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallShape {
    pub params: Vec<crate::register_meta::SlotKind>,
    pub ret: crate::register_meta::SlotKind,
    pub rest: Option<CallRest>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallRest {
    pub fixed: u16,
    pub storage: vn_core::ArrayStorage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MirEntryKind {
    Loop { nest: u32 },
    LoopExit,
    Resume,
    Catch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MirSecondaryEntry {
    pub block: BlockId,
    pub ip: u32,

    pub live: Vec<ValueId>,

    pub kind: MirEntryKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OsrRequest {
    pub ip: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompileKind {
    Call,
    Loops(u32),
    Resume(usize),
}

impl MirProto {
    #[inline]
    pub fn call_shape_at(&self, ip: u32) -> Option<&CallShape> {
        let at = self
            .call_sites
            .binary_search_by_key(&ip, |(site, _)| *site)
            .ok()?;
        self.call_shapes.get(self.call_sites[at].1 as usize)
    }

    #[inline]
    pub fn closure_proto_at(&self, ip: u32) -> Option<u32> {
        let at = self
            .closure_sites
            .binary_search_by_key(&ip, |(site, _)| *site)
            .ok()?;
        Some(self.closure_sites[at].1)
    }

    pub fn unwind_at(&self, value: ValueId) -> &[FieldStore] {
        self.unwinds
            .binary_search_by_key(&value.0, |unwind| unwind.at.0)
            .map_or(&[], |at| &self.unwinds[at].stores)
    }

    pub fn block(&self, id: BlockId) -> &MirBlock {
        &self.blocks[id.0 as usize]
    }

    #[inline]
    pub fn value_ty(&self, v: ValueId) -> SlotKind {
        self.values[v.0 as usize].ty.slot_kind()
    }

    #[inline]
    pub fn elem_storage(&self, v: ValueId) -> vn_core::ArrayStorage {
        self.values[v.0 as usize].ty.element_storage()
    }

    #[inline]
    pub fn reg(&self, v: ValueId) -> u32 {
        self.regs.get(v.0 as usize).copied().unwrap_or(0)
    }

    pub fn osr_unit(&self, ip: usize) -> Option<CompileKind> {
        if self.is_resume_entry(ip) {
            return Some(CompileKind::Resume(ip));
        }
        self.secondary_entries.iter().find_map(|e| match e.kind {
            MirEntryKind::Loop { nest } if e.ip as usize == ip => Some(CompileKind::Loops(nest)),
            MirEntryKind::Loop { .. }
            | MirEntryKind::LoopExit
            | MirEntryKind::Resume
            | MirEntryKind::Catch => None,
        })
    }

    pub fn loop_nests(&self) -> std::collections::BTreeSet<u32> {
        self.secondary_entries
            .iter()
            .filter_map(|e| match e.kind {
                MirEntryKind::Loop { nest } => Some(nest),
                MirEntryKind::LoopExit | MirEntryKind::Resume | MirEntryKind::Catch => None,
            })
            .collect()
    }

    pub fn nest_after(&self, nest: u32) -> Option<u32> {
        self.secondary_entries
            .iter()
            .filter_map(|e| match e.kind {
                MirEntryKind::Loop { nest: other } => (other > nest).then_some(other),
                MirEntryKind::LoopExit | MirEntryKind::Resume | MirEntryKind::Catch => None,
            })
            .min()
    }

    pub fn loop_exit(&self, block: BlockId) -> Option<&MirSecondaryEntry> {
        self.secondary_entries
            .iter()
            .find(|e| e.block == block && e.kind == MirEntryKind::LoopExit)
    }

    pub fn catch_at(&self, ip: usize) -> Option<&MirSecondaryEntry> {
        self.secondary_entries
            .iter()
            .find(|e| e.ip as usize == ip && e.kind == MirEntryKind::Catch)
    }

    pub fn catch_of(&self, block: BlockId) -> Option<&MirSecondaryEntry> {
        self.secondary_entries
            .iter()
            .find(|e| e.block == block && e.kind == MirEntryKind::Catch)
    }

    pub fn is_resume_entry(&self, ip: usize) -> bool {
        self.secondary_entries
            .iter()
            .any(|e| e.ip as usize == ip && e.kind == MirEntryKind::Resume)
    }

    #[inline]
    pub fn captured_reg(&self, var: SsaVar) -> Option<u32> {
        self.captured
            .iter()
            .find_map(|(v, reg)| (*v == var).then_some(*reg))
    }

    pub fn map_registers(&mut self, f: impl Fn(u32) -> u32) {
        for r in self
            .regs
            .iter_mut()
            .chain(self.captured.iter_mut().map(|(_, reg)| reg))
        {
            *r = f(*r);
        }
    }
}
