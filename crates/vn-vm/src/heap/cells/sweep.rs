use super::*;

impl CellSpace {
    pub(super) fn sweep_block(&mut self, block: NonNull<Block>) {
        let class = block_ref(block).class as usize;
        if self.check_allocs && self.classes[class].active == Some(block) {
            // Fail-stop under GC verification: sweeping the block being
            // allocated into means the mutator and sweeper disagree.
            panic!("sweeping the active block");
        }
        let cell = CELL_CLASSES[class];
        Self::settle_holes(block);
        let b = block_ref_mut(block);
        let used = b.used as usize;
        b.hole = 0;
        b.visit = 0;
        b.fresh = 0;
        b.nursing = false;
        let mut live = 0usize;
        let mut freed = 0usize;
        let mut dead_until = used;
        for i in (0..used).rev() {
            let r = b.cell_at(i, cell);
            let h = header(r);
            if b.is_marked(i) {
                live += 1;
                b.visit |= h.state & (NEEDS_DROP | SIDE_TABLE);
                Self::free_between(b, i + 1, dead_until, cell);
                dead_until = i;
                continue;
            }
            let state = SlotState::from_byte(h.state);
            if state != SlotState::Free {
                if matches!(state, SlotState::Old | SlotState::Remembered) {
                    let bytes = self.cell_bytes(r) + crate::heap::bytes::external_bytes(self, r);
                    self.old_bytes = self.old_bytes.saturating_sub(bytes);
                }
                if h.state & NEEDS_DROP != 0 {
                    unsafe { Self::drop_object(r) };
                }
                h.state = SlotState::Free as u8;
                freed += 1;
            }
        }
        Self::free_between(b, 0, dead_until, cell);
        self.swept_freed += freed as u64;
        b.clear_marks();
        let was_empty = b.live == 0;
        b.live = live as u32;
        b.tenured = live as u32;
        if b.swept == 0 {
            self.dirty_count -= 1;
        }
        b.swept = 1;
        match (was_empty, live == 0) {
            (true, false) => self.empty_blocks -= 1,
            (false, true) => self.empty_blocks += 1,
            (true, true) | (false, false) => {}
        }
    }

    fn free_between(b: &mut Block, from: usize, to: usize, cell: usize) {
        if from < to {
            let at = |index: usize| b.cells_start() + (index * cell) as u64;
            let (start, end) = (at(from), at(to));
            b.give_back(start, end, cell);
        }
    }

    pub(super) fn settle_holes(block: NonNull<Block>) {
        let b = block_ref(block);
        let cell = CELL_CLASSES[b.class as usize];
        for (at, hole) in b.holes() {
            for i in 0..hole.cells as usize {
                let r = unsafe { HeapRef::from_addr_unchecked(at + (i * cell) as u64) };
                header(r).state = SlotState::Free as u8;
            }
        }
    }

    fn should_return_empty_block(&self) -> bool {
        let block_bytes = vn_types::cell::BLOCK_BYTES as u64;
        let cushion = self
            .nursery_bytes
            .max(self.block_bytes() / 10)
            .max(block_bytes);
        let other_empty_bytes = (self.empty_blocks as u64 - 1) * block_bytes;
        other_empty_bytes + block_bytes > cushion
    }

    pub(in crate::heap) fn clear_stale_marks(&mut self) {
        for queue in &self.dirty {
            for &block in queue {
                let b = block_ref_mut(block);
                if b.swept == 0 {
                    b.clear_marks();
                }
            }
        }
    }

    pub(in crate::heap) fn begin_major(&mut self) -> usize {
        let mut freed = 0;
        let large: Vec<HeapRef> = self
            .large
            .keys()
            .map(|&addr| unsafe { HeapRef::from_addr_unchecked(addr) })
            .collect();
        for r in large {
            let h = header(r);
            if h.state & MAJOR_MARK != 0 {
                h.state &= !MAJOR_MARK;
                if h.state & STATE_MASK != SlotState::Old as u8 {
                    set_age(r, SlotState::Old);
                }
            } else {
                self.release(r);
                freed += 1;
            }
        }
        self.detach_all();
        self.runs.clear();
        self.large_born.clear();
        self.opened = 0;
        for class in 0..self.classes.len() {
            for block in self.reusable[class].drain(..) {
                block_ref_mut(block).queued = 0;
            }
            self.dirty[class].clear();
            for &block in self.classes[class].blocks.iter().rev() {
                block_ref_mut(block).swept = 0;
                self.dirty[class].push(block);
            }
        }
        self.dirty_count = self.dirty.iter().map(Vec::len).sum();
        freed
    }

    pub(in crate::heap) fn sweep_some(&mut self, budget: usize) -> usize {
        let mut done = 0;
        let mut returned: Vec<std::collections::BTreeSet<u64>> =
            self.classes.iter().map(|_| Default::default()).collect();
        'classes: for class in 0..self.classes.len() {
            while let Some(&block) = self.dirty[class].last() {
                if block_ref(block).swept != 0 {
                    self.dirty[class].pop();
                    continue;
                }
                if done >= budget {
                    break 'classes;
                }
                self.dirty[class].pop();
                self.sweep_block(block);
                done += 1;
                if block_ref(block).live == 0 && self.should_return_empty_block() {
                    self.empty_blocks -= 1;
                    Block::free(block);
                    returned[class].insert(block.as_ptr() as u64);
                } else if Self::has_room(block, CELL_CLASSES[class]) {
                    self.queue_reusable(class, block);
                }
            }
        }
        for (class, gone) in returned.iter().enumerate() {
            if !gone.is_empty() {
                self.classes[class]
                    .blocks
                    .retain(|&b| !gone.contains(&(b.as_ptr() as u64)));
            }
        }
        done
    }

    pub(in crate::heap) fn force_sweep(&mut self) {
        self.detach_all();
        for (class, &cell) in CELL_CLASSES.iter().enumerate() {
            while let Some(block) = self.dirty[class].pop() {
                if block_ref(block).swept != 0 {
                    continue;
                }
                self.sweep_block(block);
                if Self::has_room(block, cell) {
                    self.queue_reusable(class, block);
                }
            }
        }
        for class in &self.classes {
            class.blocks.iter().copied().for_each(Self::settle_holes);
        }
    }
}
