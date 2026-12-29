use super::*;

impl CellSpace {
    pub(super) fn used_of(&self, class_index: usize, block: NonNull<Block>) -> usize {
        let b = block_ref(block);
        let class = &self.classes[class_index];
        if class.active == Some(block) && class.at_the_end {
            let cell = CELL_CLASSES[class_index] as u64;
            ((class.lane.bump - b.cells_start()) / cell) as usize
        } else {
            b.used as usize
        }
    }

    pub(super) fn free_count_of(&self, class_index: usize, block: NonNull<Block>) -> usize {
        let class = &self.classes[class_index];
        let unopened = if class.active == Some(block) && !class.at_the_end {
            ((class.limit - class.lane.bump) / CELL_CLASSES[class_index] as u64) as usize
        } else {
            0
        };
        let holes = block_ref(block).holes();
        unopened + holes.map(|(_, hole)| hole.cells as usize).sum::<usize>()
    }

    fn new_block(&mut self, class: usize) -> NonNull<Block> {
        let block = Block::alloc(class as u8);
        self.classes[class].blocks.push(block);
        self.empty_blocks += 1;
        block
    }

    pub(super) fn has_room(block: NonNull<Block>, cell: usize) -> bool {
        let b = block_ref(block);
        b.is_vacant() || b.hole != 0 || b.used < cells_per_block(cell) as u32
    }

    fn block_with_room(&mut self, class: usize) -> NonNull<Block> {
        let cell = CELL_CLASSES[class];
        while let Some(block) = self.reusable[class].pop() {
            block_ref_mut(block).queued = 0;
            if Self::has_room(block, cell) {
                return block;
            }
        }
        while let Some(block) = self.dirty[class].pop() {
            if block_ref(block).swept != 0 {
                continue;
            }
            self.sweep_block(block);
            if Self::has_room(block, cell) {
                return block;
            }
        }
        self.new_block(class)
    }

    pub(super) fn queue_reusable(&mut self, class: usize, block: NonNull<Block>) {
        let b = block_ref_mut(block);
        if b.queued == 0 {
            b.queued = 1;
            self.reusable[class].push(block);
        }
    }

    fn activate(&mut self, class: usize, block: NonNull<Block>) {
        let b = block_ref_mut(block);
        if b.is_vacant() {
            b.start_over();
        }
        self.classes[class].active = Some(block);
        self.open_run(class);
    }

    fn open_run(&mut self, class: usize) -> bool {
        let cell = CELL_CLASSES[class];
        let Some(block) = self.classes[class].active else {
            return false;
        };
        let b = block_ref_mut(block);
        let hole = b.first_hole();
        let (start, limit) = match hole {
            Some((at, hole)) => {
                b.hole = hole.next;
                (at, at + (hole.cells as usize * cell) as u64)
            }
            None => (b.used_end(cell), b.cells_start() + cells_span(cell)),
        };
        if start == limit {
            return false;
        }
        let held = &mut self.classes[class];
        held.at_the_end = hole.is_none();
        held.limit = limit;
        held.lane.start = start;
        held.lane.bump = start;
        held.lane.end = start;
        self.widen_run(class);
        true
    }

    fn widen_run(&mut self, class: usize) {
        const RUN_BYTES: usize = 16 * 1024;
        let cell = CELL_CLASSES[class];
        let cells = self.run_cells.unwrap_or((RUN_BYTES / cell).max(1));
        let held = &mut self.classes[class];
        let end = held.limit.min(held.lane.end + (cells * cell) as u64);
        self.opened += end - held.lane.end;
        held.lane.end = end;
    }

    fn close_run(&mut self, class: usize) {
        let cell = CELL_CLASSES[class];
        let held = &mut self.classes[class];
        let Some(block) = held.active else {
            return;
        };
        let lane = std::mem::take(&mut held.lane);
        let limit = std::mem::take(&mut held.limit);
        let b = block_ref_mut(block);
        if lane.bump > lane.start {
            b.nursing = true;
            self.runs.push(Run {
                start: lane.start,
                end: lane.bump,
            });
        }
        if std::mem::take(&mut held.at_the_end) {
            b.used = ((lane.bump - b.cells_start()) / cell as u64) as u32;
        } else if lane.bump < limit {
            b.give_back(lane.bump, limit, cell);
        }
    }

    pub(super) fn detach(&mut self, class: usize) {
        self.close_run(class);
        if let Some(block) = self.classes[class].active.take()
            && Self::has_room(block, CELL_CLASSES[class])
        {
            self.queue_reusable(class, block);
        }
    }

    pub(in crate::heap) fn detach_all(&mut self) {
        for class in 0..self.classes.len() {
            self.detach(class);
        }
    }

    #[inline]
    fn take(&mut self, class: usize) -> HeapRef {
        let cell = CELL_CLASSES[class] as u64;
        loop {
            let lane = &mut self.classes[class].lane;
            if lane.bump < lane.end {
                let r = lane.bump;
                lane.bump += cell;
                return unsafe { HeapRef::from_addr_unchecked(r) };
            }
            self.refill(class);
        }
    }

    #[cold]
    fn refill(&mut self, class: usize) {
        let held = &self.classes[class];
        if held.lane.end < held.limit {
            self.widen_run(class);
            return;
        }
        self.close_run(class);
        if self.open_run(class) {
            return;
        }
        self.classes[class].active = None;
        let block = self.block_with_room(class);
        self.activate(class, block);
    }

    #[inline(always)]
    pub(in crate::heap) fn take_cell(
        &mut self,
        body_bytes: usize,
        kind: u8,
        state: SlotState,
    ) -> HeapRef {
        let bytes = HEADER_BYTES + body_bytes;
        let (r, class) = match class_for(bytes) {
            Some(class) => (self.take(class), class as u8),
            None => (self.take_large(bytes), CELL_CLASS_LARGE),
        };
        *header(r) = ObjHeader {
            state: state as u8,
            kind,
            class,
            _pad: 0,
            type_id: 0,
        };
        if state == SlotState::Old {
            self.old_births += 1;
        }
        if class == CELL_CLASS_LARGE {
            if state == SlotState::Young {
                self.large_born.push(r);
            }
        } else if state == SlotState::Old {
            let b = block_ref_mut(block_of(r.addr()));
            b.tenured += 1;
            b.fresh += 1;
        }
        if self.native {
            self.native_roots.push(r);
        }
        r
    }

    #[cold]
    fn take_large(&mut self, bytes: usize) -> HeapRef {
        assert!(
            bytes <= u32::MAX as usize,
            "a single cell over 4 GiB is not supported"
        );
        let ptr = unsafe { alloc_zeroed(large_layout(bytes)) };
        let ptr = NonNull::new(ptr)
            .unwrap_or_else(|| std::alloc::handle_alloc_error(large_layout(bytes)));
        let r = unsafe { HeapRef::from_addr_unchecked(ptr.as_ptr() as u64) };
        self.large.insert(r.addr(), bytes);
        self.opened += bytes as u64;
        r
    }

    pub(crate) fn release(&mut self, r: HeapRef) {
        let h = header(r);
        let class = h.class;
        let raw_state = h.state;
        let state = SlotState::from_byte(raw_state);
        if self.check_allocs && state == SlotState::Free {
            panic!("double release of cell {r:?}");
        }
        if matches!(state, SlotState::Old | SlotState::Remembered) {
            let bytes = self.cell_bytes(r) + crate::heap::bytes::external_bytes(self, r);
            self.old_bytes = self.old_bytes.saturating_sub(bytes);
        }
        if h.state & NEEDS_DROP != 0 {
            unsafe { Self::drop_object(r) }
        }
        h.state = SlotState::Free as u8;
        if class == CELL_CLASS_LARGE {
            let bytes = self.large.remove(&r.addr()).expect("a large cell");
            unsafe { dealloc(r.as_ptr::<u8>(), large_layout(bytes)) };
        } else {
            let check = self.check_allocs;
            let block = block_of(r.addr());
            if check {
                let b = block_ref(block);
                let cell_size = CELL_CLASSES[b.class as usize];
                let start = b.cells_start();
                let end = start + cells_span(cell_size);
                if b.class != class {
                    panic!(
                        "released cell {r:?} with class {class} inside block of class {}",
                        b.class
                    );
                }
                if r.addr() < start || r.addr() >= end {
                    panic!(
                        "released cell {r:?} outside block cells (class {class}, state {raw_state}, kind {}, start {start:#x}, end {end:#x})",
                        h.kind
                    );
                }
            }
            let b = block_ref_mut(block);
            let cell = CELL_CLASSES[class as usize];
            b.tenured -= 1;
            b.give_back(r.addr(), r.addr() + cell as u64, cell);
            if b.swept != 0 {
                self.queue_reusable(class as usize, block);
            }
        }
    }

    pub(in crate::heap) fn lies_dead(&self, run: Run) -> bool {
        let b = block_ref(block_of(run.start));
        b.fresh == 0 && b.visit == 0 && !self.check_allocs
    }

    pub(in crate::heap) fn cells_of(&self, run: Run) -> (usize, u64) {
        let cell = CELL_CLASSES[block_ref(block_of(run.start)).class as usize];
        ((run.end - run.start) as usize / cell, run.end - run.start)
    }

    pub(in crate::heap) fn cell_in(&self, run: Run, index: usize) -> HeapRef {
        let cell = CELL_CLASSES[block_ref(block_of(run.start)).class as usize];
        unsafe { HeapRef::from_addr_unchecked(run.start + (index * cell) as u64) }
    }

    pub(in crate::heap) fn give_back(&mut self, run: Run, cells: std::ops::Range<usize>) {
        if cells.is_empty() {
            return;
        }
        let b = block_ref_mut(block_of(run.start));
        let cell = CELL_CLASSES[b.class as usize];
        let at = |index: usize| run.start + (index * cell) as u64;
        b.give_back(at(cells.start), at(cells.end), cell);
    }

    pub(in crate::heap) fn bury(&mut self, r: HeapRef) {
        let h = header(r);
        if h.state & NEEDS_DROP != 0 {
            unsafe { Self::drop_object(r) };
        }
        h.state = SlotState::Free as u8;
    }

    pub(in crate::heap) fn settle_young(&mut self, r: HeapRef) {
        set_age(r, SlotState::Survivor);
        if header(r).class != CELL_CLASS_LARGE {
            block_ref_mut(block_of(r.addr())).tenured += 1;
        }
    }

    pub(in crate::heap) fn end_runs(&mut self, runs: &[Run]) {
        for run in runs {
            let block = block_of(run.start);
            let b = block_ref_mut(block);
            b.fresh = 0;
            b.nursing = false;
            let class = b.class as usize;
            if Self::has_room(block, CELL_CLASSES[class]) {
                self.queue_reusable(class, block);
            }
        }
        self.opened = 0;
    }

    pub(crate) fn young_cells(&self) -> usize {
        let closed: usize = self.runs.iter().map(|&run| self.cells_of(run).0).sum();
        let open = self
            .classes
            .iter()
            .zip(CELL_CLASSES)
            .map(|(class, cell)| (class.lane.bump - class.lane.start) as usize / cell)
            .sum::<usize>();
        closed + open + self.large_born.len()
    }
}
