use super::map::MapKey;
use super::slot_index::{Probe, SlotIndex};
use crate::memory::ExternalLedger;
use crate::vm_value::{CellVec, VmValue};

const LINEAR_MAX: usize = 8;
const TOMBSTONE: MapKey = MapKey(VmValue::from_raw_parts(u64::MAX, 1));

#[derive(Clone, Debug)]
pub struct OrderedTable<V: Copy> {
    entries: CellVec<(MapKey, V)>,
    index: SlotIndex,
    live: u32,
}

#[inline(always)]
fn is_live<V>(entry: &(MapKey, V)) -> bool {
    entry.0 .0.raw_tag() != TOMBSTONE.0.raw_tag()
}

impl<V: Copy> Default for OrderedTable<V> {
    #[inline(always)]
    fn default() -> Self {
        Self {
            entries: CellVec::new(),
            index: SlotIndex::default(),
            live: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct TableLayout {
    pub entries_ptr: usize,
    pub entries_len: usize,
    pub slots_ptr: usize,
    pub slots_len: usize,
    pub entry_bytes: usize,
    pub key: usize,
}

impl<V: Copy> OrderedTable<V> {
    pub const LEN_OFF: usize = std::mem::offset_of!(Self, live);
    pub const ENTRY_VALUE_OFF: usize = std::mem::offset_of!((MapKey, V), 1);
    pub const LAYOUT: TableLayout = TableLayout {
        entries_ptr: std::mem::offset_of!(Self, entries) + CellVec::<(MapKey, V)>::PTR_OFF,
        entries_len: std::mem::offset_of!(Self, entries) + CellVec::<(MapKey, V)>::LEN_OFF,
        slots_ptr: std::mem::offset_of!(Self, index) + SlotIndex::SLOTS_PTR_OFF,
        slots_len: std::mem::offset_of!(Self, index) + SlotIndex::SLOTS_LEN_OFF,
        entry_bytes: Self::entry_bytes(),
        key: std::mem::offset_of!((MapKey, V), 0) + std::mem::offset_of!(MapKey, 0),
    };

    #[inline(always)]
    pub fn new() -> Self {
        Self::default()
    }

    pub const fn entry_bytes() -> usize {
        std::mem::size_of::<(MapKey, V)>()
    }

    /// Empty table over `cap` caller-owned entry slots; the table never frees them.
    #[inline(always)]
    pub unsafe fn inline(data: *mut u8, cap: usize) -> Self {
        Self {
            entries: unsafe { CellVec::inline(data as *mut (MapKey, V), 0, cap) },
            index: SlotIndex::default(),
            live: 0,
        }
    }

    pub fn with_capacity(cap: usize) -> Self {
        let mut t = Self {
            entries: CellVec::from_vec(Vec::with_capacity(cap)),
            index: SlotIndex::default(),
            live: 0,
        };
        if cap > LINEAR_MAX {
            t.index = SlotIndex::for_entries(cap);
        }
        t
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.live as usize
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    #[inline(always)]
    fn holds(&self, position: usize, key: &MapKey) -> bool {
        self.entries[position].0 == *key
    }

    #[inline(always)]
    fn position(&self, key: &MapKey) -> Option<usize> {
        if self.index.is_absent() {
            return self.entries.iter().position(|e| e.0 == *key);
        }
        match self.index.probe(key, |at| self.holds(at, key)) {
            Probe::Found(at) => Some(at),
            Probe::Vacant(_) => None,
        }
    }

    #[inline]
    pub fn get(&self, key: &MapKey) -> Option<&V> {
        self.position(key).map(|p| &self.entries[p].1)
    }

    #[inline]
    pub fn get_mut(&mut self, key: &MapKey) -> Option<&mut V> {
        self.position(key).map(|p| &mut self.entries[p].1)
    }

    #[inline]
    pub fn contains_key(&self, key: &MapKey) -> bool {
        self.position(key).is_some()
    }

    pub fn insert(&mut self, key: MapKey, val: V) -> Option<V> {
        let vacant = if self.index.is_absent() {
            match self.entries.iter().position(|e| e.0 == key) {
                Some(at) => return Some(std::mem::replace(&mut self.entries[at].1, val)),
                None => None,
            }
        } else {
            match self.index.probe(&key, |at| self.holds(at, &key)) {
                Probe::Found(at) => {
                    return Some(std::mem::replace(&mut self.entries[at].1, val));
                }
                Probe::Vacant(at) => Some(at),
            }
        };
        let bytes_before = self.heap_bytes();
        let position = self.entries.len();
        self.entries.push((key, val));
        self.live += 1;
        match vacant {
            Some(at) if self.index.fits(position + 1) => self.index.occupy(at, &key, position),
            Some(_) => self.rebuild_index(),
            None if position + 1 > LINEAR_MAX => self.rebuild_index(),
            None => {}
        }
        let bytes_after = self.heap_bytes();
        if bytes_after > bytes_before {
            ExternalLedger::grow((bytes_after - bytes_before) as usize);
        }
        None
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.entries.heap_capacity() * std::mem::size_of::<(MapKey, V)>()
            + self.index.heap_bytes()) as u64
    }

    pub fn remove(&mut self, key: &MapKey) -> Option<V> {
        let p = self.position(key)?;
        let val = self.entries[p].1;
        self.entries[p].0 = TOMBSTONE;
        self.live -= 1;
        let dead = self.entries.len() - self.live as usize;
        if dead > LINEAR_MAX && dead > self.live as usize {
            self.compact();
        }
        Some(val)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index = SlotIndex::default();
        self.live = 0;
    }

    fn compact(&mut self) {
        self.entries.edit(|entries| entries.retain(is_live));
        if self.entries.len() > LINEAR_MAX {
            self.rebuild_index();
        } else {
            self.index = SlotIndex::default();
        }
    }

    #[cold]
    fn rebuild_index(&mut self) {
        let mut index = SlotIndex::for_entries(self.entries.len() + 1);
        for (position, entry) in self.entries.iter().enumerate() {
            if is_live(entry) {
                index.append(&entry.0, position);
            }
        }
        self.index = index;
    }

    #[inline]
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&MapKey, &V)> + '_ {
        Live {
            inner: self.entries.iter(),
            left: self.live as usize,
        }
        .map(|e| (&e.0, &e.1))
    }

    #[inline]
    pub fn keys(&self) -> impl ExactSizeIterator<Item = &MapKey> + '_ {
        self.iter().map(|(k, _)| k)
    }

    #[inline]
    pub fn values(&self) -> impl ExactSizeIterator<Item = &V> + '_ {
        self.iter().map(|(_, v)| v)
    }

    #[inline]
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> + '_ {
        self.entries
            .iter_mut()
            .filter(|e| is_live(e))
            .map(|e| &mut e.1)
    }

    pub fn drain(&mut self) -> impl Iterator<Item = (MapKey, V)> + '_ {
        self.index = SlotIndex::default();
        self.live = 0;
        let all = self.entries.as_slice().to_vec();
        self.entries.clear();
        all.into_iter().filter(is_live)
    }
}

struct Live<'a, V: Copy> {
    inner: std::slice::Iter<'a, (MapKey, V)>,
    left: usize,
}

impl<'a, V: Copy> Iterator for Live<'a, V> {
    type Item = &'a (MapKey, V);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let e = self.inner.find(|e| is_live(e))?;
        self.left -= 1;
        Some(e)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl<'a, V: Copy> ExactSizeIterator for Live<'a, V> {}

impl<V: Copy + PartialEq> PartialEq for OrderedTable<V> {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().all(|(k, v)| other.get(k) == Some(v))
    }
}

impl<V: Copy + Eq> Eq for OrderedTable<V> {}
