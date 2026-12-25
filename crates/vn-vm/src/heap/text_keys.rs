use super::cells::CellSpace;
use super::obj::HeapObj;
use hashbrown::HashTable;
use rustc_hash::FxHasher;
use std::cell::Cell;
use std::hash::Hasher;
use vn_types::HeapRef;

#[repr(transparent)]
#[derive(Debug, Default)]
pub struct TextKey(Cell<u32>);

impl TextKey {
    pub(crate) fn forget(&self) {
        self.0.set(0);
    }

    #[inline(always)]
    fn slot(&self) -> usize {
        self.0.get() as usize
    }
}

struct Known {
    hash: u64,
    cell: HeapRef,
    slot: u32,
}

pub(crate) enum Found {
    Key(HeapRef),
    Unknown(TextHash),
}

impl Found {
    pub(crate) fn cell(self) -> Option<HeapRef> {
        match self {
            Found::Key(cell) => Some(cell),
            Found::Unknown(_) => None,
        }
    }
}

pub(crate) struct TextHash(u64);

pub(crate) struct TextKeys {
    by_text: HashTable<Known>,
    cells: Vec<Option<HeapRef>>,
    vacant: Vec<u32>,
    retired: Vec<u32>,
    settling: Vec<u32>,
}

impl Default for TextKeys {
    fn default() -> Self {
        Self {
            by_text: HashTable::new(),
            cells: vec![None],
            vacant: Vec::new(),
            retired: Vec::new(),
            settling: Vec::new(),
        }
    }
}

impl TextHash {
    #[inline]
    fn of(text: &str) -> Self {
        let mut hasher = FxHasher::default();
        hasher.write(text.as_bytes());
        Self(hasher.finish().rotate_left(26))
    }
}

#[inline]
fn holds(cells: &CellSpace, cell: HeapRef, text: &str) -> bool {
    matches!(cells.get(cell), HeapObj::Str(_, held) if held.as_str() == text)
}

impl TextKeys {
    pub(super) const CELLS_OFF: usize = std::mem::offset_of!(Self, cells);

    pub(crate) fn len(&self) -> usize {
        self.by_text.len()
    }

    #[inline]
    fn entry_of(&self, cells: &CellSpace, hash: &TextHash, text: &str) -> Option<&Known> {
        self.by_text.find(hash.0, |known| {
            known.hash == hash.0 && holds(cells, known.cell, text)
        })
    }

    #[inline]
    pub(crate) fn find(&self, cells: &CellSpace, text: &str) -> Found {
        let hash = TextHash::of(text);
        match self.entry_of(cells, &hash, text) {
            Some(known) => Found::Key(known.cell),
            None => Found::Unknown(hash),
        }
    }

    #[inline(always)]
    pub(crate) fn known(&self, key: &TextKey) -> Option<HeapRef> {
        self.cells[key.slot()]
    }

    #[inline]
    pub(crate) fn find_cell(&self, cells: &CellSpace, key: &TextKey, text: &str) -> Found {
        if let Some(known) = self.known(key) {
            return Found::Key(known);
        }
        let hash = TextHash::of(text);
        match self.entry_of(cells, &hash, text) {
            Some(known) => {
                key.0.set(known.slot);
                Found::Key(known.cell)
            }
            None => Found::Unknown(hash),
        }
    }

    pub(crate) fn adopt(&mut self, cells: &CellSpace, cell: HeapRef, hash: TextHash) {
        let HeapObj::Str(key, _) = cells.get(cell) else {
            unreachable!("only a text is adopted as a text key");
        };
        let slot = self.vacant.pop().unwrap_or_else(|| {
            self.cells.push(None);
            (self.cells.len() - 1) as u32
        });
        self.cells[slot as usize] = Some(cell);
        let hash = hash.0;
        self.by_text
            .insert_unique(hash, Known { hash, cell, slot }, |known| known.hash);
        key.0.set(slot);
    }

    pub(crate) fn release(&mut self, cell: HeapRef, key: &TextKey, text: &str) {
        if self.known(key) != Some(cell) {
            return;
        }
        let slot = key.0.get();
        if let Ok(entry) = self
            .by_text
            .find_entry(TextHash::of(text).0, |known| known.slot == slot)
        {
            entry.remove();
        }
        self.cells[key.slot()] = None;
        self.retired.push(slot);
    }

    pub(super) fn begin_full_mark(&mut self) {
        self.settling = std::mem::take(&mut self.retired);
    }

    #[inline(always)]
    pub(super) fn settle(&self, key: &TextKey) {
        if self.known(key).is_none() {
            key.forget();
        }
    }

    pub(super) fn end_full_mark(&mut self, doomed: impl Fn(HeapRef) -> bool) {
        self.vacant.append(&mut self.settling);
        let (cells, retired) = (&mut self.cells, &mut self.retired);
        self.by_text.retain(|known| {
            let dies = doomed(known.cell);
            if dies {
                cells[known.slot as usize] = None;
                retired.push(known.slot);
            }
            !dies
        });
    }

    pub(super) fn held_cells(&self) -> impl Iterator<Item = HeapRef> + '_ {
        self.by_text.iter().map(|known| known.cell)
    }
}
