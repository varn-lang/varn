use std::rc::Rc;
use std::sync::Arc;

use super::super::inline_cache::{DirectCallSlot, FeedbackVector, PolyICSlot};
use super::super::pool::PoolEntry;
use super::definition::{CodeState, FunctionProto, OsrCode, OsrLookup};
use crate::mir::CompileKind;

impl FunctionProto {
    pub fn osr_unit(&self, ip: usize) -> Option<CompileKind> {
        self.mir.get().and_then(|mir| mir.osr_unit(ip))
    }

    pub fn osr_lookup(&self, unit: CompileKind, epoch: u64) -> OsrLookup {
        self.jit_osr
            .borrow()
            .iter()
            .find(|code| code.unit == unit && code.epoch == epoch)
            .map_or(OsrLookup::Uncompiled, |code| match &code.state {
                CodeState::Pending(job) => OsrLookup::Pending(job.clone()),
                CodeState::Failed => OsrLookup::Unavailable,
                CodeState::Ready(installed) => OsrLookup::Ready(installed.entry),
            })
    }

    pub fn remember_osr(&self, code: OsrCode) {
        let mut entries = self.jit_osr.borrow_mut();
        entries.retain(|e| e.unit != code.unit);
        entries.push(code);
    }

    pub fn osr_invalidate(&self, epoch: u64) -> bool {
        let mut entries = self.jit_osr.borrow_mut();
        let before = entries.len();
        entries.retain(|e| e.epoch != epoch);
        entries.len() != before
    }

    pub fn frame_layout(&self) -> Rc<crate::register_meta::FrameLayout> {
        Rc::clone(
            self.frame_layout
                .get_or_init(|| Rc::new(crate::register_meta::FrameLayout::for_proto(self))),
        )
    }

    pub fn ensure_ic(&self) {
        let n = self.cache_count;
        if n == 0 {
            return;
        }
        let mut ic = self.ic_cache.borrow_mut();
        if ic.is_empty() {
            ic.resize_with(n, PolyICSlot::new);
        }
        let mut fb = self.feedback.borrow_mut();
        if fb.sites.is_empty() {
            *fb = FeedbackVector::new(n);
        }
    }

    pub fn ensure_direct(&self) {
        let n = self.direct_count;
        if n == 0 {
            return;
        }
        let mut dc = self.direct_cache.borrow_mut();
        if dc.is_empty() {
            dc.resize_with(n, DirectCallSlot::new);
        }
    }

    pub fn resolved_shape(&self, idx: usize) -> Option<Rc<crate::Shape>> {
        if let Some((_, s)) = self
            .resolved_shapes
            .borrow()
            .iter()
            .find(|(i, _)| *i as usize == idx)
        {
            return Some(Rc::clone(s));
        }
        let keys = match self.chunk.constants.get(idx) {
            Some(PoolEntry::Shape(k)) => k,
            Some(
                PoolEntry::Literal(_)
                | PoolEntry::Function(_)
                | PoolEntry::Layout(_)
                | PoolEntry::Variant(_),
            )
            | None => return None,
        };
        let mut shape = crate::root_shape();
        for k in keys {
            shape = shape.transition(Arc::clone(k));
        }
        self.resolved_shapes
            .borrow_mut()
            .push((idx as u32, Rc::clone(&shape)));
        Some(shape)
    }
}
