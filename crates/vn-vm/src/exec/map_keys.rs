use super::ctx::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use vn_types::value::MapKey;

type KeyBucket = (u32, i64);

const TUPLE_BUCKET: u32 = u32::MAX;
const ENUM_BUCKET: u32 = u32::MAX - 1;
const RECORD_BUCKET: u32 = u32::MAX - 2;

fn same_value_zero(n: f64) -> VmValue {
    if n.is_nan() {
        VmValue::from_f64(f64::NAN)
    } else if n == 0.0 {
        VmValue::from_f64(0.0)
    } else {
        VmValue::from_f64(n)
    }
}

impl ExecCtx {
    pub fn canonical_key(&mut self, key: VmValue) -> VmValue {
        if key.is_f64() {
            return same_value_zero(key.as_f64());
        }
        let Some(bucket) = self.structural_bucket(key) else {
            return key;
        };
        if let Some(known) = self.known_key(key, bucket) {
            return known;
        }
        unsafe { &mut *self.hashable_keys.get() }
            .entry(bucket)
            .or_default()
            .push(key);
        key
    }

    pub fn probe_key(&self, key: VmValue) -> VmValue {
        if key.is_f64() {
            return same_value_zero(key.as_f64());
        }
        self.structural_bucket(key)
            .and_then(|bucket| self.known_key(key, bucket))
            .unwrap_or(key)
    }

    pub fn store_in_map(&mut self, map: VmValue, key: VmValue, value: VmValue) {
        let key = self.canonical_key(key);
        self.heap.map_store(map, key, value);
    }

    pub fn store_in_set(&mut self, set: VmValue, item: VmValue) {
        let item = self.canonical_key(item);
        self.heap.set_store(set, item);
    }

    pub(crate) fn find_map_key(&self, key: VmValue) -> Option<MapKey> {
        self.heap.lookup_map_key(self.probe_key(key))
    }

    fn structural_bucket(&self, key: VmValue) -> Option<KeyBucket> {
        let family = match self.instance_class_id(key) {
            Some(class_id) => vn_types::ClassObj::find_by_id(class_id)
                .is_some_and(|class| class.layout().is_value)
                .then_some(class_id),
            None => self.composite_bucket(key),
        }?;
        Some((family, super::value_hash::structural_hash(key, &self.heap)))
    }

    fn known_key(&self, key: VmValue, bucket: KeyBucket) -> Option<VmValue> {
        unsafe { &*self.hashable_keys.get() }
            .get(&bucket)?
            .iter()
            .copied()
            .find(|&known| known == key || super::compare::same_value(known, key, &self.heap))
    }

    fn composite_bucket(&self, v: VmValue) -> Option<u32> {
        if !v.is_heap() {
            return None;
        }
        if self.heap.variant(v.as_heap()).is_some() {
            return Some(ENUM_BUCKET);
        }
        match self.heap.get(v.as_heap()) {
            Some(HeapObj::Tuple(_)) => Some(TUPLE_BUCKET),
            Some(HeapObj::Object(_)) => Some(RECORD_BUCKET),
            Some(
                HeapObj::Str(..)
                | HeapObj::Array(_)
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
                | HeapObj::Upvalue(_)
                | HeapObj::BigInt(_)
                | HeapObj::Decimal(_),
            )
            | None => None,
        }
    }

    fn instance_class_id(&self, v: VmValue) -> Option<u32> {
        if !v.is_heap() {
            return None;
        }
        self.heap.instance(v.as_heap()).map(|inst| inst.class_id)
    }
}
