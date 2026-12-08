use super::cells::SlotState;
use super::structs::HeapInner;
use crate::value::VmValue;
use vn_types::HeapRef;

impl HeapInner {
    #[inline(always)]
    pub(crate) fn needs_minor_gc(&self) -> bool {
        self.young.is_full()
    }

    #[inline(always)]
    pub(crate) fn is_young(&self, v: VmValue) -> bool {
        if !v.is_heap() {
            return false;
        }
        matches!(
            self.cells.state(v.as_heap()),
            SlotState::Young | SlotState::Survivor
        )
    }

    #[inline]
    pub(crate) fn remembers_whole(&self, parent: HeapRef) -> bool {
        if self.cells.header_kind(parent) == vn_types::cell::CELL_KIND_INSTANCE {
            return true;
        }
        !matches!(
            self.cells.get(parent),
            super::obj::HeapObj::Map(_) | super::obj::HeapObj::Set(_)
        )
    }

    #[inline]
    pub(crate) fn store_field(
        &mut self,
        target: HeapRef,
        field: &vn_core::layout::FieldLayout,
        value: VmValue,
    ) -> bool {
        let stored = self
            .instance(target)
            .is_some_and(|instance| instance.write_field(field, value).is_ok());
        if stored {
            self.write_barrier(target, value);
        }
        stored
    }

    #[inline]
    pub(crate) fn store_field_at(
        &mut self,
        target: HeapRef,
        offset: u32,
        tag: Option<vn_core::FieldKind>,
        value: VmValue,
    ) -> bool {
        let stored = self
            .instance(target)
            .is_some_and(|instance| instance.write_field_at(offset, tag, value).is_ok());
        if stored {
            self.write_barrier(target, value);
        }
        stored
    }

    #[inline(always)]
    pub fn write_barrier(&mut self, parent: HeapRef, new_val: VmValue) {
        if !new_val.is_heap() {
            return;
        }
        let child = new_val.as_heap();
        if !self.is_young(new_val) {
            return;
        }
        let state = self.cells.state(parent);
        if matches!(state, SlotState::Young | SlotState::Survivor) {
            return;
        }
        const EDGE_CAP: usize = 1 << 16;
        if self.remembers_whole(parent) || self.young.edges.len() >= EDGE_CAP {
            if state != SlotState::Remembered {
                self.cells.set_state(parent, SlotState::Remembered);
                self.young.remembered.push(parent);
            }
        } else {
            self.young.edges.push((parent, child));
        }
    }

    #[inline]
    pub(crate) fn remember(&mut self, parent: HeapRef) {
        let state = self.cells.state(parent);
        if state == SlotState::Old {
            self.cells.set_state(parent, SlotState::Remembered);
            self.young.remembered.push(parent);
        }
    }

    pub(crate) fn remember_upvalue(&mut self, upvalue: &crate::closure::VmUpvalue) {
        if std::rc::Rc::strong_count(&upvalue.inner) == 1 {
            return;
        }
        if !self.is_young(upvalue.traced_value()) {
            return;
        }
        if !upvalue.inner.borrow().remembered.replace(true) {
            self.young_upvalues.push(upvalue.clone());
        }
    }

    #[inline(always)]
    pub(crate) fn needs_gc(&self) -> bool {
        self.cells.old_bytes >= self.gc_threshold
    }

    pub(crate) fn adapt_nursery(&mut self, born: usize, survived: usize) {
        const FLOOR_BYTES: u64 = 1 << 20;
        const SHRINK_AT_OR_BELOW_PERMILLE: usize = 20;
        const MIN_DEAD_PERMILLE: usize = 125;
        const GROWTH_FACTOR: u64 = 2;
        if born == 0 {
            return;
        }
        let ceiling = self.nursery_bytes;
        let floor = FLOOR_BYTES.min(ceiling);
        let permille = survived * 1000 / born;
        if permille <= SHRINK_AT_OR_BELOW_PERMILLE {
            self.nursery_target = (self.nursery_target / 2).max(floor);
            self.nursery_scale_permille = 1000;
        } else {
            self.nursery_target = (self.nursery_target * 2).min(ceiling);
            let dead = (1000 - permille).max(MIN_DEAD_PERMILLE);
            self.nursery_scale_permille = (1_000_000 / dead) as u64;
        }
        self.nursery_retained_floor = survived as u64 * self.young.avg_cell_bytes * GROWTH_FACTOR;
        vn_types::memory::ExternalLedger::set_budget(self.nursery_effective_bytes());
    }

    pub(crate) fn nursery_effective_bytes(&self) -> u64 {
        const MAX_BYTES: u64 = 512 << 20;
        (self.nursery_target * self.nursery_scale_permille / 1000)
            .max(self.nursery_retained_floor)
            .min(MAX_BYTES)
    }

    pub(crate) fn recompute_young_limit(&mut self) {
        const MIN_LIMIT: u64 = 1024;
        let limit = (self.nursery_effective_bytes() / self.young.avg_cell_bytes).max(MIN_LIMIT);
        self.young.limit_cells = self.stress_cells.map_or(limit, |cells| limit.min(cells));
    }

    pub(crate) fn compact_interners(&mut self) {
        let cells = &self.cells;
        let doomed = |r: &mut HeapRef| cells.state(*r) == SlotState::Free || cells.will_die(*r);
        self.string_interner.retain(|_, idx| !doomed(idx));
        self.bigint_interner.retain(|_, idx| !doomed(idx));
        self.decimal_interner.retain(|_, idx| !doomed(idx));
        self.identity_index.retain(|_, idx| !doomed(idx));
    }

    pub(super) fn major_threshold(live_bytes: u64, nursery_bytes: u64) -> u64 {
        const HEAP_GROWTH_FACTOR: u64 = 2;
        (HEAP_GROWTH_FACTOR * live_bytes).max(HEAP_GROWTH_FACTOR * nursery_bytes)
    }

    pub(crate) fn collect(&mut self, roots: &[HeapRef]) -> usize {
        let started = crate::gc_trace::enabled().then(std::time::Instant::now);
        let freed = self.mark_and_sweep(roots);
        self.young.retired += self.young.born.len() as u64;
        self.young.born.clear();
        self.young.survivors.clear();
        self.young.remembered.clear();
        self.young.edges.clear();
        self.young_cells.clear();
        self.young_lazies.clear();
        for upvalue in self.young_upvalues.drain(..) {
            upvalue.inner.borrow().remembered.set(false);
        }
        self.young.bytes = 0;
        self.gc_collections += 1;
        self.gc_total_freed += freed as u64;
        self.live_bytes_after_major = self.cells.old_bytes;
        self.gc_threshold = Self::major_threshold(self.live_bytes_after_major, self.nursery_bytes);
        self.recalibrate_threshold = self.cells.dirty_blocks() > 0;
        vn_types::memory::ExternalLedger::reset();
        self.recompute_young_limit();
        self.verify_heap(super::verify::Phase::Major, roots);
        if let Some(started) = started {
            crate::gc_trace::major(
                self.gc_collections,
                freed,
                self.live_bytes_after_major,
                self.gc_threshold,
                started.elapsed(),
            );
        }
        freed
    }

    pub(crate) fn settle_sweeps(&mut self, budget: usize) {
        let done = self.cells.sweep_some(budget);
        if done > 0 {
            crate::gc_trace::sweeps(
                done,
                self.cells.dirty_blocks(),
                self.cells.block_bytes(),
                self.cells.old_bytes,
            );
        }
        if self.recalibrate_threshold && self.cells.dirty_blocks() == 0 {
            self.recalibrate_threshold = false;
            self.live_bytes_after_major = self.cells.old_bytes;
            self.gc_threshold =
                Self::major_threshold(self.live_bytes_after_major, self.nursery_bytes);
        }
    }

    pub(crate) fn live_count(&self) -> usize {
        self.cells.live_count()
    }
}
