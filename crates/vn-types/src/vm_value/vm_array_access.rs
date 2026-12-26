use super::packed::for_storage;
use super::{ArrayRepr, BoxedElems, CellVec, Packed, VmArray, VmValue};
use crate::memory::ExternalLedger;
use vn_core::ArrayStorage;

#[inline(always)]
fn push_vec<T: Copy>(v: &mut CellVec<T>, val: T) {
    let heap_before = v.heap_capacity();
    v.push(val);
    let heap_after = v.heap_capacity();
    if heap_after > heap_before {
        ExternalLedger::grow((heap_after - heap_before) * std::mem::size_of::<T>());
    }
}

#[inline(always)]
fn store_packed<T: Packed>(items: &mut CellVec<T>, idx: usize, val: VmValue) -> Option<bool> {
    if idx >= items.len() {
        return Some(false);
    }
    T::pack(val).map(|packed| {
        items[idx] = packed;
        true
    })
}

#[inline(always)]
fn push_packed<T: Packed>(items: &mut CellVec<T>, val: VmValue) -> bool {
    T::pack(val).map(|packed| push_vec(items, packed)).is_some()
}

fn unpack_all<T: Packed>(items: &CellVec<T>, element: u32) -> Vec<VmValue> {
    items.iter().map(|&item| read(item, element)).collect()
}

#[inline(always)]
fn read<T: Packed>(item: T, element: u32) -> VmValue {
    if element == 0 {
        item.unpack()
    } else {
        item.unpack().with_type(element)
    }
}

impl VmArray {
    #[inline(always)]
    pub(super) fn bare(&self, val: VmValue) -> VmValue {
        let element = self.repr().element();
        if element != 0 && val.type_bits() == element {
            val.with_type(0)
        } else {
            val
        }
    }

    #[inline(always)]
    fn sealed(&self, val: VmValue) -> VmValue {
        let element = self.repr().element();
        if element != 0 && val.type_bits() == 0 {
            val.with_type(element)
        } else {
            val
        }
    }

    pub fn adopt_element(&self, id: u32) {
        self.repr_mut().remember_element(id);
        if let ArrayRepr::Boxed(_, boxed) = self.repr_mut() {
            for item in boxed.items.iter_mut() {
                *item = self.sealed(*item);
            }
        }
    }

    #[inline]
    pub fn get_vm(&self, idx: usize) -> Option<VmValue> {
        crate::match_repr!(
            self.repr(),
            (element, items) => items.get(idx).map(|&item| read(item, *element)),
            boxed(boxed) => boxed.get(idx).copied(),
        )
    }

    #[inline]
    pub fn set_vm(&self, idx: usize, val: VmValue) -> bool {
        let val = self.bare(val);
        let stored = crate::match_repr!(
            self.repr_mut(),
            items => store_packed(items, idx, val),
            boxed(boxed) => Some(match boxed.items.get_mut(idx) {
                Some(slot) => {
                    *slot = self.sealed(val);
                    true
                }
                None => false,
            }),
        );
        match stored {
            Some(done) => done,
            None => {
                self.migrate_to_boxed()[idx] = self.sealed(val);
                true
            }
        }
    }

    #[inline]
    pub fn push_vm(&self, val: VmValue) {
        let val = self.bare(val);
        let pushed = crate::match_repr!(
            self.repr_mut(),
            items => push_packed(items, val),
            boxed(boxed) => {
                let holds_items = !boxed.items.is_empty();
                if holds_items {
                    push_vec(&mut boxed.items, self.sealed(val));
                }
                holds_items
            },
        );
        if !pushed {
            self.push_repr_change(val);
        }
    }

    #[cold]
    fn push_repr_change(&self, val: VmValue) {
        if self.repr().storage() != ArrayStorage::Boxed {
            self.migrate_to_boxed().push(self.sealed(val));
            return;
        }
        let storage = ArrayRepr::infer_storage(&[val]);
        for_storage!(
            storage,
            Elem => {
                ExternalLedger::grow(std::mem::size_of::<Elem>());
                self.replace(ArrayRepr::from_storage_owned(storage, vec![val]));
            },
            boxed => self.migrate_to_boxed().push(self.sealed(val)),
        )
    }

    pub fn repack(&self, storage: ArrayStorage) {
        if self.repr().storage() == storage {
            return;
        }
        let items: Vec<VmValue> = (0..self.len())
            .filter_map(|i| self.get_vm(i))
            .map(|item| self.bare(item))
            .collect();
        if ArrayRepr::effective_storage(storage, &items) != storage {
            return;
        }
        let repr = ArrayRepr::from_storage_owned(storage, items);
        ExternalLedger::grow(repr.heap_bytes() as usize);
        self.replace(repr);
    }

    pub(super) fn replace(&self, mut repr: ArrayRepr) {
        repr.remember_element(self.repr().element());
        *self.repr_mut() = repr;
    }

    #[inline]
    pub fn pop_vm(&self) -> Option<VmValue> {
        crate::match_repr!(
            self.repr_mut(),
            (element, items) => items.pop().map(|item| read(item, *element)),
            boxed(boxed) => boxed.items.pop(),
        )
    }

    #[cold]
    fn migrate_to_boxed(&self) -> &mut CellVec<VmValue> {
        let unpacked = crate::match_repr!(
            self.repr(),
            (element, items) => Some(unpack_all(items, *element)),
            boxed(_boxed) => None,
        );
        if let Some(values) = unpacked {
            ExternalLedger::grow(values.capacity() * std::mem::size_of::<VmValue>());
            self.replace(ArrayRepr::Boxed(
                0,
                BoxedElems::new(CellVec::from_vec(values)),
            ));
        }
        let ArrayRepr::Boxed(_, boxed) = self.repr_mut() else {
            unreachable!("the array was boxed above")
        };
        &mut boxed.items
    }
}
