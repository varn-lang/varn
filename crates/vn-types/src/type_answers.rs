use std::cell::Cell;

const SLOTS: usize = 64;
const NOTHING_HELD: u64 = u64::MAX;

#[repr(C)]
struct Answer {
    held: Cell<u64>,
    told: Cell<u64>,
}

#[repr(transparent)]
pub struct TypeAnswers([Answer; SLOTS]);

impl Default for TypeAnswers {
    fn default() -> Self {
        Self(std::array::from_fn(|_| Answer {
            held: Cell::new(NOTHING_HELD),
            told: Cell::new(0),
        }))
    }
}

impl TypeAnswers {
    pub const SLOT_MASK: u64 = SLOTS as u64 - 1;
    pub const SLOT_SCALE: u32 = std::mem::size_of::<Answer>().trailing_zeros();
    pub const HELD_OFF: usize = std::mem::offset_of!(Answer, held);
    pub const TOLD_OFF: usize = std::mem::offset_of!(Answer, told);
    pub const CLASS_SHIFT: u32 = 32;
    pub const WANTED_SHIFT: u32 = 1;

    pub fn remember(&self, class_id: u32, type_id: u32, wanted: u32, fits: bool) {
        let held = u64::from(type_id) | u64::from(class_id) << Self::CLASS_SHIFT;
        let mixed = u64::from(type_id) ^ u64::from(class_id) ^ u64::from(wanted);
        let slot = &self.0[(mixed & Self::SLOT_MASK) as usize];
        slot.held.set(held);
        slot.told
            .set(u64::from(wanted) << Self::WANTED_SHIFT | u64::from(fits));
    }
}
