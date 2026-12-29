use super::*;
use crate::heap::text_keys::TextKeys;

const AHEAD: usize = 64;
const PARENTS_AHEAD: usize = 16;

pub(crate) struct MarkQueue {
    arriving: [Option<HeapRef>; AHEAD],
    turn: usize,
    parents: Vec<HeapRef>,
}

impl Default for MarkQueue {
    fn default() -> Self {
        Self {
            arriving: [None; AHEAD],
            turn: 0,
            parents: Vec::new(),
        }
    }
}

impl MarkQueue {
    #[inline(always)]
    fn rotate(&mut self, incoming: Option<HeapRef>, mark: impl Fn(HeapRef) -> bool) {
        let arrived = std::mem::replace(&mut self.arriving[self.turn], incoming);
        self.turn = (self.turn + 1) % AHEAD;
        if let Some(r) = arrived
            && mark(r)
        {
            self.parents.push(r);
        }
    }

    #[inline(always)]
    pub(crate) fn reach(&mut self, r: HeapRef, mark: impl Fn(HeapRef) -> bool) {
        blocks::prefetch_cell(r.addr(), 2 * blocks::CACHE_LINE);
        self.rotate(Some(r), mark);
    }

    #[inline(always)]
    pub(crate) fn next(&mut self, mark: impl Fn(HeapRef) -> bool + Copy) -> Option<HeapRef> {
        for _ in 0..AHEAD {
            if !self.parents.is_empty() {
                break;
            }
            self.rotate(None, mark);
        }
        let parent = self.parents.pop();
        if let Some(at) = self.parents.len().checked_sub(PARENTS_AHEAD) {
            blocks::prefetch_cell(self.parents[at].addr(), 2 * blocks::CACHE_LINE);
        }
        parent
    }
}

impl CellSpace {
    #[inline(always)]
    pub(crate) fn expect_soon(cells: &[HeapRef], at: usize) {
        if let Some(r) = cells.get(at + AHEAD) {
            blocks::prefetch_cell(r.addr(), blocks::CACHE_LINE);
        }
    }

    #[inline(always)]
    pub(crate) fn mark_young(r: HeapRef) -> bool {
        let h = header(r);
        if h.state & MINOR_MARK != 0 {
            return false;
        }
        let state = h.state & STATE_MASK;
        if state != SlotState::Young as u8 && state != SlotState::Survivor as u8 {
            return false;
        }
        h.state |= MINOR_MARK;
        if state == SlotState::Young as u8 && h.class != CELL_CLASS_LARGE {
            block_ref_mut(block_of(r.addr())).fresh += 1;
        }
        has_references(r)
    }

    pub(crate) fn mark_major(&self, r: HeapRef, text_keys: &TextKeys) -> bool {
        let h = header(r);
        let state = h.state & STATE_MASK;
        if state == SlotState::Free as u8 {
            return false;
        }
        let class = h.class;
        let fresh = if class == CELL_CLASS_LARGE {
            if h.state & MAJOR_MARK != 0 {
                return false;
            }
            h.state |= MAJOR_MARK;
            true
        } else {
            let block = block_of(r.addr());
            let b = block_ref_mut(block);
            let cell = CELL_CLASSES[class as usize];
            let index = ((r.addr() - b.cells_start()) / cell as u64) as usize;
            b.mark(index)
        };
        if fresh && state != SlotState::Old as u8 {
            set_age(r, SlotState::Old);
        }
        if !fresh {
            return false;
        }
        if self.body_of(r) == CellBody::Object
            && let HeapObj::Str(key, _) = self.get(r)
        {
            text_keys.settle(key);
            return false;
        }
        has_references(r)
    }

    #[inline(always)]
    pub(crate) fn is_marked(&self, r: HeapRef) -> bool {
        let h = header(r);
        if h.class == CELL_CLASS_LARGE {
            return h.state & MAJOR_MARK != 0;
        }
        let b = block_ref(block_of(r.addr()));
        let cell = CELL_CLASSES[h.class as usize];
        let index = ((r.addr() - b.cells_start()) / cell as u64) as usize;
        b.is_marked(index)
    }

    #[inline(always)]
    pub(crate) fn is_minor_marked(r: HeapRef) -> bool {
        header(r).state & MINOR_MARK != 0
    }

    pub(crate) fn is_condemned(&self, r: HeapRef) -> bool {
        header(r).class != CELL_CLASS_LARGE
            && block_ref(block_of(r.addr())).swept == 0
            && !self.is_marked(r)
    }

    pub(crate) fn will_die(&self, r: HeapRef) -> bool {
        self.state(r) != SlotState::Free && !self.is_marked(r)
    }

    #[inline(always)]
    pub(crate) fn set_state_raw(r: HeapRef, state: SlotState) {
        set_age(r, state);
    }

    #[inline(always)]
    pub(crate) fn take_traced(r: HeapRef) -> bool {
        let h = header(r);
        if h.state & TRACED != 0 {
            return false;
        }
        h.state |= TRACED;
        true
    }

    #[inline(always)]
    pub(crate) fn clear_traced(r: HeapRef) {
        header(r).state &= !TRACED;
    }

    #[inline(always)]
    pub(crate) fn raw_state(r: HeapRef) -> u8 {
        header(r).state
    }
}
