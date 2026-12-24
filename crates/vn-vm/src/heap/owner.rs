use std::cell::Cell;

use vn_types::HeapRef;

use super::structs::HeapInner;
use crate::value::VmValue;

#[derive(Default)]
pub(crate) struct Owner(Cell<Option<HeapRef>>);

impl Owner {
    pub(crate) fn set(&self, at: HeapRef) {
        self.0.set(Some(at));
    }

    pub(crate) fn clear(&self) {
        self.0.set(None);
    }

    pub(crate) fn get(&self) -> Option<HeapRef> {
        self.0.get()
    }
}

impl HeapInner {
    pub(crate) fn remember_owner(&mut self, owner: &Owner) {
        if let Some(at) = owner.get()
            && !self.cells.is_condemned(at)
        {
            self.remember(at);
        }
    }

    pub(crate) fn owner_barrier(&mut self, owner: &Owner, stored: VmValue) {
        if self.is_young(stored) {
            self.remember_owner(owner);
        }
    }
}
