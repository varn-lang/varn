pub const BLOCK_BYTES: usize = 256 * 1024;
pub const CELL_ALIGN: usize = 16;

pub const MAX_MARK_WORDS: usize = BLOCK_BYTES / 16 / 64;
pub const BLOCK_HEAD_BYTES: usize = 2096;

pub const CELL_CLASSES: [usize; 24] = [
    16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 640, 768,
    1024, 1536, 2048,
];

const CLASS_GRANULE: usize = 8;
const LARGEST_CLASS: usize = CELL_CLASSES[CELL_CLASSES.len() - 1];
const CLASS_BY_GRANULES: [u8; LARGEST_CLASS / CLASS_GRANULE + 1] = {
    let mut classes = [0; LARGEST_CLASS / CLASS_GRANULE + 1];
    let mut class = 0;
    let mut granules = 0;
    while granules < classes.len() {
        if granules * CLASS_GRANULE > CELL_CLASSES[class] {
            class += 1;
        }
        classes[granules] = class as u8;
        granules += 1;
    }
    classes
};

#[inline(always)]
pub const fn class_for(bytes: usize) -> Option<usize> {
    if bytes > LARGEST_CLASS {
        return None;
    }
    Some(CLASS_BY_GRANULES[bytes.div_ceil(CLASS_GRANULE)] as usize)
}

pub fn cells_per_block(cell: usize) -> usize {
    (BLOCK_BYTES - BLOCK_HEAD_BYTES) / cell
}

pub const INLINE_ARRAY_MAX: usize = 32;
pub const MIN_INLINE_ELEMS: usize = 4;

pub const HEADER_BYTES: usize = 8;
pub const HEADER_STATE_OFF: usize = 0;
pub const HEADER_KIND_OFF: usize = 1;
pub const HEADER_CLASS_OFF: usize = 2;
pub const HEADER_TYPE_OFF: usize = 4;
pub const TYPE_UNPROVABLE: u32 = u32::MAX;

pub const CELL_CLASS_LARGE: u8 = u8::MAX;

pub const CELL_KIND_TEXT: u8 = 0;
pub const CELL_KIND_ARRAY: u8 = 1;
pub const CELL_KIND_BYTES: u8 = 4;
pub const CELL_KIND_MAP: u8 = 11;
pub const CELL_KIND_SET: u8 = 12;
pub const CELL_KIND_BIGINT: u8 = 16;
pub const CELL_KIND_DECIMAL: u8 = 17;
pub const CELL_KIND_INSTANCE: u8 = 0xFF;
pub const CELL_KIND_VARIANT: u8 = 0xFE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellBody {
    Instance,
    Variant,
    Object,
}

impl CellBody {
    #[inline(always)]
    pub const fn of(kind: u8) -> Self {
        match kind {
            CELL_KIND_INSTANCE => Self::Instance,
            CELL_KIND_VARIANT => Self::Variant,
            _ => Self::Object,
        }
    }
}

pub const STATE_NEEDS_DROP: u8 = 0x10;
pub const STATE_SIDE_TABLE: u8 = 0x08;

pub const INST_CELL_DATA_OFF: usize = HEADER_BYTES;

pub fn instance_colocated_body_bytes(payload_size: u32) -> usize {
    8 + (payload_size as usize).div_ceil(8) * 8
}

pub const LANE_START_OFF: usize = 0;
pub const LANE_BUMP_OFF: usize = 8;
pub const LANE_END_OFF: usize = 16;
pub const LANE_SIZE: usize = 24;

pub const SIZE_CLASS_LANE_OFF: usize = 24;
pub const SIZE_CLASS_STRIDE: usize = 72;
pub const BLOCK_VISIT_OFF: usize = 3;

pub const VEC_PTR_OFF: usize = 8;
