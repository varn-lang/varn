use super::cells::MarkQueue;
use vn_types::HeapRef;

pub struct YoungGen {
    pub(crate) limit_cells: u64,
    pub(crate) bytes: u64,
    pub(crate) avg_cell_bytes: u64,
    pub(crate) born: Vec<HeapRef>,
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
            limit_cells: 0,
            bytes: 0,
            avg_cell_bytes: 24,
            born: Vec::new(),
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

impl YoungGen {
    pub fn alloc_count(&self) -> u64 {
        self.retired + self.born.len() as u64
    }

    #[inline(always)]
    pub(crate) fn is_full(&self) -> bool {
        self.born.len() as u64 >= self.limit_cells
    }

    #[inline(always)]
    pub(crate) fn len(&self) -> usize {
        self.born.len()
    }

    pub(crate) fn born_len_byte_offset() -> usize {
        std::mem::offset_of!(YoungGen, born) + vn_types::cell::VEC_LEN_OFF
    }

    pub(crate) fn limit_byte_offset() -> usize {
        std::mem::offset_of!(YoungGen, limit_cells)
    }

    pub(crate) fn probe_born_layout() {
        use vn_types::cell::{VEC_CAP_OFF, VEC_LEN_OFF, VEC_PTR_OFF};
        const LEN: usize = 3;
        const CAP: usize = 7;
        let mut probe: Vec<HeapRef> = Vec::with_capacity(CAP);
        for i in 0..LEN {
            // Fake addresses for layout probing only; they are compared as
            // words below and never dereferenced.
            probe.push(unsafe { HeapRef::from_addr_unchecked(0x1000 + i as u64 * 8) });
        }
        let words = crate::vec_words::probe(&probe);
        assert_eq!(
            (words.ptr_off, words.len_off, words.cap_off),
            (VEC_PTR_OFF, VEC_LEN_OFF, VEC_CAP_OFF),
            "born layout probe: Vec<HeapRef> words are not where the JIT reads them"
        );
        assert_eq!(
            Self::born_len_byte_offset(),
            std::mem::offset_of!(Self, born) + VEC_LEN_OFF,
            "born layout probe: born length offset disagrees with the Vec layout"
        );
    }
}
