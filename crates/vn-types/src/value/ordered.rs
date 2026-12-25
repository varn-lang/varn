use super::map::MapKey;
use crate::memory::ExternalLedger;
use crate::vm_value::{CellVec, VmValue};
use rustc_hash::FxHashMap;

const LINEAR_MAX: usize = 8;
const TOMBSTONE: MapKey = MapKey(VmValue::from_raw_parts(u64::MAX, 1));

fn index_bytes(capacity: usize) -> usize {
    capacity * (std::mem::size_of::<(MapKey, u32)>() + 1)
}

#[derive(Clone, Debug)]
pub struct OrderedTable<V: Copy> {
    entries: CellVec<(MapKey, V)>,
    index: Option<FxHashMap<MapKey, u32>>,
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
            index: None,
            live: 0,
        }
    }
}

impl<V: Copy> OrderedTable<V> {
    pub const LEN_OFF: usize = std::mem::offset_of!(Self, live);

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
            index: None,
            live: 0,
        }
    }

    pub fn with_capacity(cap: usize) -> Self {
        let mut t = Self {
            entries: CellVec::from_vec(Vec::with_capacity(cap)),
            index: None,
            live: 0,
        };
        if cap > LINEAR_MAX {
            t.index = Some(FxHashMap::with_capacity_and_hasher(cap, Default::default()));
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

    #[inline]
    fn position(&self, key: &MapKey) -> Option<usize> {
        match &self.index {
            Some(index) => index.get(key).map(|&p| p as usize),
            None => self.entries.iter().position(|e| e.0 == *key),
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
        if let Some(p) = self.position(&key) {
            return Some(std::mem::replace(&mut self.entries[p].1, val));
        }
        let heap_before = self.entries.heap_capacity();
        let index_before = self.index.as_ref().map_or(0, |i| i.capacity());
        let pos = self.entries.len() as u32;
        self.entries.push((key, val));
        self.live += 1;
        match &mut self.index {
            Some(index) => {
                index.insert(key, pos);
            }
            None if self.entries.len() > LINEAR_MAX => self.rebuild_index(),
            None => {}
        }
        let heap_after = self.entries.heap_capacity();
        if heap_after > heap_before {
            ExternalLedger::grow((heap_after - heap_before) * std::mem::size_of::<(MapKey, V)>());
        }
        ExternalLedger::grow(
            index_bytes(self.index.as_ref().map_or(0, |i| i.capacity()))
                - index_bytes(index_before),
        );
        None
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.entries.heap_capacity() * std::mem::size_of::<(MapKey, V)>()
            + index_bytes(self.index.as_ref().map_or(0, |i| i.capacity()))) as u64
    }

    pub fn remove(&mut self, key: &MapKey) -> Option<V> {
        let p = self.position(key)?;
        if let Some(index) = &mut self.index {
            index.remove(key);
        }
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
        self.index = None;
        self.live = 0;
    }

    fn compact(&mut self) {
        self.entries.edit(|entries| entries.retain(is_live));
        if self.index.is_some() || self.entries.len() > LINEAR_MAX {
            self.rebuild_index();
        }
    }

    fn rebuild_index(&mut self) {
        let mut index = FxHashMap::with_capacity_and_hasher(self.entries.len(), Default::default());
        for (pos, e) in self.entries.iter().enumerate() {
            if is_live(e) {
                index.insert(e.0, pos as u32);
            }
        }
        self.index = Some(index);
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
        self.index = None;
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
