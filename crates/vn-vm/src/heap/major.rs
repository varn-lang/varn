use super::children::for_each_child;
use super::structs::HeapInner;
use vn_types::HeapRef;

impl HeapInner {
    pub(super) fn mark_and_sweep(&mut self, roots: &[HeapRef]) -> usize {
        let mark_started = std::time::Instant::now();
        self.cells.clear_stale_marks();
        self.text_keys.begin_full_mark();
        let (cells, text_keys) = (&self.cells, &self.text_keys);
        let mark = |r| cells.mark_major(r, text_keys);
        let mut work = std::mem::take(&mut self.major_work);
        for &root in roots {
            work.reach(root, mark);
        }
        while let Some(r) = work.next(mark) {
            for_each_child(cells, r, &self.identity_index, None, &mut |child| {
                work.reach(child, mark);
            });
        }
        self.major_work = work;
        let marked = mark_started.elapsed();
        self.compact_interners();
        let freed = self.cells.begin_major();
        crate::gc_trace::major_phases(marked, std::time::Duration::ZERO);
        freed
    }
}
