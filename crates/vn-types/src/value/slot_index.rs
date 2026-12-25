use super::map::MapKey;
use crate::vm_value::CellVec;

const SLOTS_PER_ENTRY: usize = 2;
const VACANT: u64 = 0;

#[derive(Clone, Debug, Default)]
pub struct SlotIndex {
    slots: CellVec<u64>,
}

pub enum Probe {
    Found(usize),
    Vacant(usize),
}

#[inline(always)]
fn spread(key: &MapKey) -> u64 {
    key.0.hash_word().wrapping_mul(SlotIndex::MULTIPLIER)
}

#[inline(always)]
fn home(spread: u64) -> usize {
    (spread ^ (spread >> SlotIndex::MARK_SHIFT)) as usize
}

#[inline(always)]
fn slot_for(spread: u64, position: usize) -> u64 {
    (spread & !SlotIndex::POSITION_MASK) | (position as u64 + 1)
}

impl SlotIndex {
    pub const MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;
    pub const MARK_SHIFT: u32 = 32;
    pub const POSITION_MASK: u64 = (1 << Self::MARK_SHIFT) - 1;
    pub const SLOTS_PTR_OFF: usize = std::mem::offset_of!(Self, slots) + CellVec::<u64>::PTR_OFF;
    pub const SLOTS_LEN_OFF: usize = std::mem::offset_of!(Self, slots) + CellVec::<u64>::LEN_OFF;

    pub fn for_entries(entries: usize) -> Self {
        let slots = (entries * SLOTS_PER_ENTRY).next_power_of_two();
        Self {
            slots: CellVec::from_vec(vec![VACANT; slots]),
        }
    }

    #[inline(always)]
    pub fn is_absent(&self) -> bool {
        self.slots.is_empty()
    }

    #[inline(always)]
    pub fn fits(&self, entries: usize) -> bool {
        entries * SLOTS_PER_ENTRY <= self.slots.len()
    }

    #[inline(always)]
    pub fn heap_bytes(&self) -> usize {
        self.slots.heap_capacity() * std::mem::size_of::<u64>()
    }

    #[inline(always)]
    pub fn probe(&self, key: &MapKey, holds_key: impl Fn(usize) -> bool) -> Probe {
        let spread = spread(key);
        let mask = self.slots.len() - 1;
        let mut at = home(spread) & mask;
        loop {
            let slot = self.slots[at];
            if slot == VACANT {
                return Probe::Vacant(at);
            }
            if (slot ^ spread) >> Self::MARK_SHIFT == 0 {
                let position = (slot & Self::POSITION_MASK) as usize - 1;
                if holds_key(position) {
                    return Probe::Found(position);
                }
            }
            at = (at + 1) & mask;
        }
    }

    #[inline(always)]
    pub fn occupy(&mut self, vacant: usize, key: &MapKey, position: usize) {
        self.slots[vacant] = slot_for(spread(key), position);
    }

    pub fn append(&mut self, key: &MapKey, position: usize) {
        match self.probe(key, |_| false) {
            Probe::Found(_) => unreachable!("a probe that matches nothing found a key"),
            Probe::Vacant(at) => self.occupy(at, key, position),
        }
    }
}
