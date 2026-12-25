use std::rc::Rc;

use vn_types::FunctionProto;

use crate::value::VmValue;

pub use vn_types::register_meta::SlotClass;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SlotAddr {
    pub class: SlotClass,
    pub idx: u32,
}

pub use vn_types::register_meta::FrameLayout;

#[repr(C)]
#[derive(Debug, Clone)]
pub struct FrameAlloc {
    pub bases: [u32; 4],
    pub layout: Rc<FrameLayout>,
}

#[repr(C)]
#[derive(Debug, Default)]
pub struct FrameStore {
    pub gpr: Vec<i64>,
    pub fpr: Vec<f64>,
    pub refs: Vec<Option<vn_types::HeapRef>>,
    pub dyn_: Vec<VmValue>,

    pub(crate) allocs: Vec<FrameAlloc>,
}

impl FrameStore {
    pub fn new() -> Self {
        Self {
            gpr: Vec::with_capacity(4096),
            fpr: Vec::with_capacity(1024),
            refs: Vec::with_capacity(2048),
            dyn_: Vec::with_capacity(8192),
            allocs: Vec::with_capacity(512),
        }
    }

    pub fn new_for_task() -> Self {
        Self {
            gpr: Vec::new(),
            fpr: Vec::new(),
            refs: Vec::new(),
            dyn_: Vec::new(),
            allocs: Vec::new(),
        }
    }

    pub fn push_frame(&mut self, proto: &Rc<FunctionProto>) -> usize {
        let layout = proto.frame_layout();
        let id = self.allocs.len();
        let mut bases = [0u32; 4];
        bases[SlotClass::Gpr.index()] = self.gpr.len() as u32;
        bases[SlotClass::Fpr.index()] = self.fpr.len() as u32;
        bases[SlotClass::Ref.index()] = self.refs.len() as u32;
        bases[SlotClass::Dyn.index()] = self.dyn_.len() as u32;
        self.gpr.extend(std::iter::repeat_n(
            0,
            layout.counts[SlotClass::Gpr.index()] as usize,
        ));
        self.fpr.extend(std::iter::repeat_n(
            0.0,
            layout.counts[SlotClass::Fpr.index()] as usize,
        ));
        self.refs.extend(std::iter::repeat_n(
            None,
            layout.counts[SlotClass::Ref.index()] as usize,
        ));
        self.dyn_.extend(std::iter::repeat_n(
            VmValue::null(),
            layout.counts[SlotClass::Dyn.index()] as usize,
        ));
        self.allocs.push(FrameAlloc { bases, layout });
        id
    }

    pub fn pop_frame(&mut self) {
        if let Some(alloc) = self.allocs.pop() {
            self.gpr
                .truncate(alloc.bases[SlotClass::Gpr.index()] as usize);
            self.fpr
                .truncate(alloc.bases[SlotClass::Fpr.index()] as usize);
            self.refs
                .truncate(alloc.bases[SlotClass::Ref.index()] as usize);
            self.dyn_
                .truncate(alloc.bases[SlotClass::Dyn.index()] as usize);
        }
    }

    pub(crate) fn split_into(&mut self, from: usize, into: &mut FrameStore) {
        let Some(bases) = self.allocs.get(from).map(|alloc| alloc.bases) else {
            return;
        };
        let at = |class: SlotClass| bases[class.index()] as usize;
        into.gpr.extend(self.gpr.drain(at(SlotClass::Gpr)..));
        into.fpr.extend(self.fpr.drain(at(SlotClass::Fpr)..));
        into.refs.extend(self.refs.drain(at(SlotClass::Ref)..));
        into.dyn_.extend(self.dyn_.drain(at(SlotClass::Dyn)..));
        into.allocs
            .extend(self.allocs.drain(from..).map(|mut alloc| {
                for (own, base) in alloc.bases.iter_mut().zip(bases) {
                    *own -= base;
                }
                alloc
            }));
    }

    pub(crate) fn bases_from(&self, from: usize) -> [u32; 4] {
        self.allocs.get(from).map_or([0; 4], |alloc| alloc.bases)
    }

    pub fn ensure_frame_size(&mut self, id: usize, register_count: usize) {
        let (bases, counts) = {
            let a = &self.allocs[id];
            (a.bases, a.layout.counts)
        };
        let need = |base: u32, count: u32, len: usize| base as usize + count as usize > len;
        if need(bases[0], counts[0], self.gpr.len()) {
            self.gpr.resize(bases[0] as usize + counts[0] as usize, 0);
        }
        if need(bases[1], counts[1], self.fpr.len()) {
            self.fpr.resize(bases[1] as usize + counts[1] as usize, 0.0);
        }
        if need(bases[2], counts[2], self.refs.len()) {
            self.refs
                .resize(bases[2] as usize + counts[2] as usize, None);
        }
        if need(bases[3], counts[3], self.dyn_.len()) {
            self.dyn_
                .resize(bases[3] as usize + counts[3] as usize, VmValue::null());
        }
        let _ = register_count;
    }

    #[inline(always)]
    pub(crate) fn slot(&self, id: usize, reg: usize) -> (SlotClass, usize) {
        let a = &self.allocs[id];
        let (class, idx) = a.layout.slots[reg];
        (class, a.bases[class.index()] as usize + idx as usize)
    }
}
