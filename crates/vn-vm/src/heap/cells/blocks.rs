use super::osmem;
use std::alloc::Layout;
use std::ptr::NonNull;
use vn_types::cell::{
    cells_per_block, BLOCK_BYTES, BLOCK_HEAD_BYTES, CELL_ALIGN, HEADER_BYTES, MAX_MARK_WORDS,
};
use vn_types::HeapRef;

pub(super) fn large_layout(bytes: usize) -> Layout {
    Layout::from_size_align(bytes, CELL_ALIGN).expect("large cell layout")
}

#[repr(C)]
pub(crate) struct Block {
    pub(crate) class: u8,
    pub(crate) swept: u8,
    pub(crate) queued: u8,
    pub(crate) visit: u8,
    pub(crate) used: u32,
    pub(crate) live: u32,
    pub(crate) hole: u32,
    pub(crate) tenured: u32,
    pub(crate) fresh: u32,
    pub(crate) nursing: bool,
    raw: u64,
    pub(crate) marks: [u64; MAX_MARK_WORDS],
}

const _: () = assert!(std::mem::size_of::<Block>() <= BLOCK_HEAD_BYTES);
const _: () = assert!(BLOCK_HEAD_BYTES.is_multiple_of(CELL_ALIGN));
const _: () = assert!(std::mem::offset_of!(Block, visit) == vn_types::cell::BLOCK_VISIT_OFF);

impl Block {
    pub(super) fn alloc(class: u8) -> NonNull<Block> {
        let (ptr, base) = osmem::map_block();
        let block = ptr.cast::<Block>();
        unsafe {
            let block = &mut *block.as_ptr();
            block.class = class;
            block.swept = 1;
            block.raw = base.as_ptr() as u64;
        }
        block
    }

    pub(super) fn free(block: NonNull<Block>) {
        let base = block_ref_raw(block).raw;
        osmem::unmap_block(unsafe { NonNull::new_unchecked(base as *mut u8) });
    }

    #[inline(always)]
    pub(super) fn base(&self) -> u64 {
        self as *const Block as u64
    }

    #[inline(always)]
    pub(super) fn cells_start(&self) -> u64 {
        self.base() + BLOCK_HEAD_BYTES as u64
    }

    #[inline(always)]
    pub(super) fn cell_at(&self, index: usize, cell: usize) -> HeapRef {
        unsafe { HeapRef::from_addr_unchecked(self.cells_start() + (index * cell) as u64) }
    }

    #[inline(always)]
    pub(super) fn mark(&mut self, index: usize) -> bool {
        let word = &mut self.marks[index / 64];
        let bit = 1u64 << (index % 64);
        if *word & bit != 0 {
            return false;
        }
        *word |= bit;
        true
    }

    #[inline(always)]
    pub(super) fn is_marked(&self, index: usize) -> bool {
        self.marks[index / 64] & (1u64 << (index % 64)) != 0
    }

    #[inline(always)]
    pub(super) fn used_end(&self, cell: usize) -> u64 {
        self.cells_start() + (self.used as usize * cell) as u64
    }

    #[inline(always)]
    fn hole_at(&self, offset: u32) -> *mut Hole {
        (self.base() + u64::from(offset) + HEADER_BYTES as u64) as *mut Hole
    }

    pub(super) fn first_hole(&self) -> Option<(u64, Hole)> {
        self.holes().next()
    }

    pub(super) fn holes(&self) -> impl Iterator<Item = (u64, Hole)> + '_ {
        let mut next = self.hole;
        std::iter::from_fn(move || {
            if next == 0 {
                return None;
            }
            let at = self.base() + u64::from(next);
            let hole = unsafe { *self.hole_at(next) };
            next = hole.next;
            Some((at, hole))
        })
    }

    pub(super) fn give_back(&mut self, start: u64, end: u64, cell: usize) {
        if end == self.used_end(cell) {
            self.used = ((start - self.cells_start()) / cell as u64) as u32;
            return;
        }
        let offset = (start - self.base()) as u32;
        let mut hole = Hole {
            next: self.hole,
            cells: ((end - start) / cell as u64) as u32,
        };
        if let Some((at, after)) = self.first_hole()
            && at == end
        {
            hole = Hole {
                next: after.next,
                cells: hole.cells + after.cells,
            };
        }
        unsafe { *self.hole_at(offset) = hole };
        self.hole = offset;
    }

    pub(super) fn is_vacant(&self) -> bool {
        self.tenured == 0 && !self.nursing
    }

    pub(super) fn start_over(&mut self) {
        self.used = 0;
        self.hole = 0;
        self.visit = 0;
    }

    pub(super) fn clear_marks(&mut self) {
        self.marks.fill(0);
    }
}

#[inline(always)]
pub(super) fn block_of(addr: u64) -> NonNull<Block> {
    unsafe { NonNull::new_unchecked((addr & !(BLOCK_BYTES as u64 - 1)) as *mut Block) }
}

#[inline(always)]
fn block_ref_raw(block: NonNull<Block>) -> &'static Block {
    unsafe { &*block.as_ptr() }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct AllocLane {
    pub(crate) start: u64,
    pub(crate) bump: u64,
    pub(crate) end: u64,
}

const _: () = assert!(std::mem::offset_of!(AllocLane, start) == vn_types::cell::LANE_START_OFF);
const _: () = assert!(std::mem::offset_of!(AllocLane, bump) == vn_types::cell::LANE_BUMP_OFF);
const _: () = assert!(std::mem::offset_of!(AllocLane, end) == vn_types::cell::LANE_END_OFF);
const _: () = assert!(std::mem::size_of::<AllocLane>() == vn_types::cell::LANE_SIZE);

#[repr(C)]
pub(crate) struct SizeClass {
    pub(super) blocks: Vec<NonNull<Block>>,
    pub(crate) lane: AllocLane,
    pub(crate) active: Option<NonNull<Block>>,
    pub(super) limit: u64,
    pub(super) at_the_end: bool,
}

impl SizeClass {
    pub(super) fn new() -> Self {
        Self {
            blocks: Vec::new(),
            lane: AllocLane::default(),
            active: None,
            limit: 0,
            at_the_end: false,
        }
    }
}

const _: () = assert!(std::mem::offset_of!(SizeClass, lane) == vn_types::cell::SIZE_CLASS_LANE_OFF);
const _: () = assert!(std::mem::size_of::<SizeClass>() == vn_types::cell::SIZE_CLASS_STRIDE);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Hole {
    pub(super) next: u32,
    pub(super) cells: u32,
}

const _: () =
    assert!(HEADER_BYTES + std::mem::size_of::<Hole>() <= vn_types::cell::CELL_CLASSES[0]);

#[derive(Clone, Copy)]
pub(crate) struct Run {
    pub(super) start: u64,
    pub(super) end: u64,
}

pub(super) const CACHE_LINE: usize = 64;

#[inline(always)]
pub(super) fn prefetch_cell(addr: u64, cell: usize) {
    #[cfg(target_arch = "x86_64")]
    if addr != 0 {
        use std::arch::x86_64::{_mm_prefetch, _MM_HINT_T0};
        unsafe {
            _mm_prefetch(addr as *const i8, _MM_HINT_T0);
            if cell > CACHE_LINE {
                _mm_prefetch((addr + CACHE_LINE as u64) as *const i8, _MM_HINT_T0);
            }
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = (addr, cell);
}

#[inline(always)]
pub(super) fn cells_span(cell: usize) -> u64 {
    (cells_per_block(cell) * cell) as u64
}
