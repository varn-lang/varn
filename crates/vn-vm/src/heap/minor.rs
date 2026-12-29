use super::cells::{CellSpace, MarkQueue, Run, SlotState};
use super::children::for_each_child;
use super::obj::HeapObj;
use super::structs::HeapInner;
use crate::value::VmValue;
use vn_types::HeapRef;

impl HeapInner {
    pub(crate) fn minor_gc(&mut self, roots: &[HeapRef]) {
        self.cells.detach_all();
        let trace = crate::gc_trace::note_start(
            self.cells.young_cells() + self.young.survivors.len(),
            self.young.minor_gc_promoted,
        );
        let mark_started = std::time::Instant::now();
        self.young.minor_gc_count += 1;
        let mut work = std::mem::take(&mut self.young.worklist);

        for &root in roots {
            work.reach(root, CellSpace::mark_young);
        }

        let mut remembered = std::mem::take(&mut self.young.remembered);
        let mut next_remembered: Vec<HeapRef> = Vec::with_capacity(remembered.len());
        for &r in &remembered {
            if self.cells.state(r) == SlotState::Free {
                continue;
            }
            if self.cells.state(r) == SlotState::Remembered {
                self.cells.set_state(r, SlotState::Old);
            }
            if self.trace_children(r, &mut work) && self.remembers_whole(r) {
                next_remembered.push(r);
            }
        }
        for &r in &remembered {
            if self.cells.state(r) != SlotState::Free {
                CellSpace::clear_traced(r);
            }
        }
        remembered.clear();
        remembered.extend_from_slice(&next_remembered);
        self.young.remembered = remembered;

        let mut edges = std::mem::take(&mut self.young.edges);
        for &(parent, child) in &edges {
            if self.cells.state(parent) == SlotState::Free {
                continue;
            }
            work.reach(child, CellSpace::mark_young);
        }

        while let Some(r) = work.next(CellSpace::mark_young) {
            self.mark_children(r, &mut work);
        }
        self.young.worklist = work;

        let marked = mark_started.elapsed();
        let sweep_started = std::time::Instant::now();
        let (born, survived) = self.sweep_young();
        let young_swept = sweep_started.elapsed();
        self.adapt_nursery(born, survived);

        edges.retain(|&(parent, child)| {
            self.cells.state(parent) != SlotState::Free && self.is_young(VmValue::from_heap(child))
        });
        edges.append(&mut self.young.edges);
        self.young.edges = edges;

        let grown = vn_types::memory::ExternalLedger::total();
        vn_types::memory::ExternalLedger::reset();
        self.recompute_young_limit();
        let sweep_budget = (self.nursery_bytes / vn_types::cell::BLOCK_BYTES as u64).max(16);
        let settle_started = std::time::Instant::now();
        self.settle_sweeps(sweep_budget as usize);
        let settled = settle_started.elapsed();
        self.verify_heap(super::verify::Phase::Minor, roots);
        crate::gc_trace::note_end(
            trace,
            self.young.minor_gc_count,
            self.young.minor_gc_promoted,
            survived,
            self.young.bytes,
            grown,
            crate::gc_trace::MinorPhases {
                mark: marked,
                young_sweep: young_swept,
                old_sweep: settled,
            },
        );
    }

    fn seed_edges(&mut self, r: HeapRef) {
        let mut found: Vec<HeapRef> = Vec::new();
        for_each_child(
            &self.cells,
            r,
            &self.identity_index,
            Some(self.young.minor_gc_count as u32),
            &mut |child| {
                if matches!(
                    self.cells.state(child),
                    SlotState::Young | SlotState::Survivor
                ) {
                    found.push(child);
                }
            },
        );
        for child in found {
            self.young.edges.push((r, child));
        }
    }

    fn mark_children(&self, r: HeapRef, work: &mut MarkQueue) {
        for_each_child(
            &self.cells,
            r,
            &self.identity_index,
            Some(self.young.minor_gc_count as u32),
            &mut |child| work.reach(child, CellSpace::mark_young),
        );
    }

    fn trace_children(&self, r: HeapRef, work: &mut MarkQueue) -> bool {
        if !CellSpace::take_traced(r) {
            return false;
        }
        let mut young = false;
        for_each_child(
            &self.cells,
            r,
            &self.identity_index,
            Some(self.young.minor_gc_count as u32),
            &mut |child| {
                if self.is_young(VmValue::from_heap(child)) {
                    young = true;
                }
                work.reach(child, CellSpace::mark_young);
            },
        );
        young
    }

    fn release_young(&mut self, r: HeapRef) {
        if self.cells.has_side_entry(r) {
            self.forget(r);
        }
        self.cells.release(r);
    }

    fn forget(&mut self, r: HeapRef) {
        if self.cells.body_of(r) != vn_types::cell::CellBody::Object {
            return;
        }
        let obj = self.cells.get(r);
        if let Some(key) = Self::identity_key(obj) {
            if self.identity_index.get(&key) == Some(&r) {
                self.identity_index.remove(&key);
            }
        } else if let HeapObj::Str(key, text) = obj {
            self.text_keys.release(r, key, text.as_str());
        }
    }

    fn keep_young(&mut self, r: HeapRef, survivors: &mut Vec<HeapRef>) {
        self.cells.settle_young(r);
        survivors.push(r);
        if let Some(key) = self.get(r).and_then(Self::identity_key) {
            self.identity_index.insert(key, r);
        }
    }

    fn visit_run(&mut self, run: Run, survivors: &mut Vec<HeapRef>) {
        let (cells, _) = self.cells.cells_of(run);
        let mut dead_until = cells;
        for index in (0..cells).rev() {
            let r = self.cells.cell_in(run, index);
            if self.cells.state(r) == SlotState::Young && !CellSpace::is_minor_marked(r) {
                if self.cells.has_side_entry(r) {
                    self.forget(r);
                }
                self.cells.bury(r);
                continue;
            }
            self.cells.give_back(run, index + 1..dead_until);
            dead_until = index;
            if self.cells.state(r) == SlotState::Young {
                self.keep_young(r, survivors);
            }
        }
        self.cells.give_back(run, 0..dead_until);
    }

    fn sweep_young(&mut self) -> (usize, usize) {
        let mut survivors = std::mem::take(&mut self.young.survivors);
        let mut next_survivors: Vec<HeapRef> = Vec::with_capacity(survivors.len());
        let mut born = 0;
        let mut bytes = 0;
        let mut runs = std::mem::take(&mut self.cells.runs);
        for &run in runs.iter().rev() {
            let (cells, span) = self.cells.cells_of(run);
            born += cells;
            bytes += span;
            if self.cells.lies_dead(run) {
                self.cells.give_back(run, 0..cells);
            } else {
                self.visit_run(run, &mut next_survivors);
            }
        }
        let mut large = std::mem::take(&mut self.cells.large_born);
        for r in large.drain(..) {
            born += 1;
            bytes += self.cells.cell_bytes(r);
            if CellSpace::is_minor_marked(r) {
                self.keep_young(r, &mut next_survivors);
            } else {
                self.release_young(r);
            }
        }
        self.cells.large_born = large;
        for (i, &r) in survivors.iter().enumerate() {
            CellSpace::expect_soon(&survivors, i);
            if CellSpace::is_minor_marked(r) {
                self.young.minor_gc_promoted += 1;
                CellSpace::set_state_raw(r, SlotState::Old);
                self.cells.old_bytes +=
                    self.cells.cell_bytes(r) + super::bytes::external_bytes(&self.cells, r);
                if self.remembers_whole(r) {
                    self.young.remembered.push(r);
                } else {
                    self.seed_edges(r);
                }
            } else {
                self.release_young(r);
            }
        }
        self.cells.end_runs(&runs);
        runs.clear();
        self.cells.runs = runs;
        let survived = next_survivors.len();
        survivors.clear();
        survivors.extend_from_slice(&next_survivors);
        self.young.survivors = survivors;
        self.young.retired += born as u64;
        self.young.bytes = bytes;
        self.young.avg_cell_bytes = (bytes / born.max(1) as u64).max(1);
        (born, survived)
    }

    pub(crate) fn young_births(&self) -> u64 {
        self.young.retired + self.cells.young_cells() as u64
    }
}
