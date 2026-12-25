use super::obj::HeapObj;
use super::str::HeapStr;
use super::structs::{Heap, HeapInner};
use super::text_keys::Found;
use crate::exec::reified::sealed_element;
use crate::value::VmValue;
use vn_types::value::MapKey;

impl HeapInner {
    pub(crate) fn lookup_str_map_key(&self, s: &str) -> Option<MapKey> {
        if let Some(sso) = VmValue::try_from_sso(s) {
            return Some(MapKey(sso));
        }
        self.text_keys
            .find(&self.cells, s)
            .cell()
            .map(|cell| MapKey(VmValue::from_heap(cell)))
    }

    pub(crate) fn lookup_map_key(&self, v: VmValue) -> Option<MapKey> {
        if v.is_f64() {
            if v.as_f64() == 0.0 {
                return Some(MapKey(VmValue::from_f64(0.0)));
            }
            return Some(MapKey(v));
        }
        if !v.is_heap() {
            return Some(MapKey(v));
        }
        match self.get(v.as_heap()) {
            Some(HeapObj::Str(key, text)) => self
                .text_keys
                .find_cell(&self.cells, key, text.as_str())
                .cell()
                .map(|cell| MapKey(VmValue::from_heap(cell))),
            Some(HeapObj::BigInt(b)) => self
                .bigint_interner
                .get(b)
                .map(|&p| MapKey(VmValue::from_heap(p))),
            Some(HeapObj::Decimal(d)) => self
                .decimal_interner
                .get(d)
                .map(|&p| MapKey(VmValue::from_heap(p))),
            Some(
                HeapObj::Array(_)
                | HeapObj::Tuple(_)
                | HeapObj::Object(_)
                | HeapObj::Buffer(_)
                | HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::VmClosure(_)
                | HeapObj::Class(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Map(_)
                | HeapObj::Set(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Range(_)
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::Upvalue(_),
            )
            | None => Some(MapKey(v)),
        }
    }

    pub fn canonical_map_key(&mut self, v: VmValue) -> MapKey {
        if v.is_f64() {
            if v.as_f64() == 0.0 {
                return MapKey(VmValue::from_f64(0.0));
            }
            return MapKey(v);
        }
        if !v.is_heap() {
            return MapKey(v);
        }
        let cell = v.as_heap();
        match self.get(cell) {
            Some(HeapObj::Str(key, text)) => {
                let hash = match self.text_keys.find_cell(&self.cells, key, text.as_str()) {
                    Found::Key(known) => return MapKey(VmValue::from_heap(known)),
                    Found::Unknown(hash) => hash,
                };
                match text {
                    HeapStr::Shared(..) | HeapStr::Inline { .. } => {
                        self.text_keys.adopt(&self.cells, cell, hash);
                        MapKey(v)
                    }
                    HeapStr::Ext { .. } | HeapStr::View { .. } | HeapStr::Trace { .. } => {
                        let text = text.to_shared();
                        MapKey(self.alloc_text_key(text, hash))
                    }
                }
            }
            Some(HeapObj::BigInt(b)) => {
                let b = b.clone();
                MapKey(self.alloc_bigint(*b))
            }
            Some(HeapObj::Decimal(d)) => {
                let d = d.clone();
                MapKey(self.intern_decimal(*d))
            }
            Some(
                HeapObj::Array(_)
                | HeapObj::Tuple(_)
                | HeapObj::Object(_)
                | HeapObj::Buffer(_)
                | HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::VmClosure(_)
                | HeapObj::Class(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Map(_)
                | HeapObj::Set(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Range(_)
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::Upvalue(_),
            )
            | None => MapKey(v),
        }
    }
}

impl Heap {
    pub(crate) fn map_store(&mut self, map: VmValue, key: VmValue, value: VmValue) {
        let at = map.as_heap();
        let Some(&HeapObj::Map(table)) = self.get(at) else {
            unreachable!("a map write reached a value that is not a map");
        };
        let key = self.canonical_map_key(key).0;
        let key = sealed_element(self, map, 0, key);
        let value = sealed_element(self, map, 1, value);
        table.write().insert(MapKey(key), value);
        self.write_barrier(at, key);
        self.write_barrier(at, value);
    }

    pub(crate) fn set_store(&mut self, set: VmValue, item: VmValue) {
        let at = set.as_heap();
        let Some(&HeapObj::Set(table)) = self.get(at) else {
            unreachable!("a set write reached a value that is not a set");
        };
        let item = self.canonical_map_key(item).0;
        let item = sealed_element(self, set, 0, item);
        table.write().insert(MapKey(item));
        self.write_barrier(at, item);
    }
}
