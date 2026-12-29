use super::cells::MarkQueue;
use vn_types::HeapRef;

pub struct YoungGen {
    pub(crate) limit: u64,
    pub(crate) bytes: u64,
    pub(crate) avg_cell_bytes: u64,
    pub(crate) survivors: Vec<HeapRef>,
    pub(crate) remembered: Vec<HeapRef>,
    pub(crate) edges: Vec<(HeapRef, HeapRef)>,
    pub(super) worklist: MarkQueue,
    pub(crate) retired: u64,
    pub minor_gc_count: u64,
    pub minor_gc_promoted: u64,
}

impl YoungGen {
    pub(crate) fn new() -> Self {
        Self {
            limit: 0,
            bytes: 0,
            avg_cell_bytes: 24,
            survivors: Vec::new(),
            remembered: Vec::new(),
            edges: Vec::new(),
            worklist: MarkQueue::default(),
            retired: 0,
            minor_gc_count: 0,
            minor_gc_promoted: 0,
        }
    }
}
