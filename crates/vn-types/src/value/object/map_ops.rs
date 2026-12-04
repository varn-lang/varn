use super::*;
use crate::value::ClassObj;

impl ObjData<[Cell<VmValue>]> {
    #[inline]
    fn slot_of(&self, name: &str) -> Option<usize> {
        let shape = self.shape();
        let ordered = shape.ordered_names();
        if ordered.len() <= 4 {
            return ordered
                .iter()
                .position(|p| p.as_ref() == name)
                .map(|position| shape.slot_at(position));
        }
        shape.property_names.get(name).copied()
    }

    #[inline]
    pub fn get(&self, name: &str) -> Option<VmValue> {
        self.field_at(self.slot_of(name)?)
    }

    fn write_slot(&self, slot: usize, value: VmValue) {
        if self.set_field_at(slot, value) {
            return;
        }
        let needs = slot - self.inline_len() + 1;
        self.reserve_overflow(needs);
        self.overflow_mut().resize(needs, VmValue::null());
        self.overflow_mut()[needs - 1] = value;
    }

    fn open_slot(&self, shape: Rc<Shape>, slot: usize, value: VmValue) {
        let count = self.shape().ordered_names().len();
        self.set_shape(shape);
        let mut carried = value;
        for at in slot..count {
            let displaced = self.field_at(at).unwrap_or_else(VmValue::null);
            self.write_slot(at, carried);
            carried = displaced;
        }
        self.write_slot(count.max(slot), carried);
    }

    pub fn insert(&self, name: RuntimeString, value: VmValue) {
        if let Some(&slot) = self.shape().property_names.get(&name) {
            self.write_slot(slot, value);
            return;
        }
        let shape = self.shape().transition(Arc::clone(&name));
        let slot = shape.property_names[&name];
        self.open_slot(shape, slot, value);
    }

    pub fn remove(&self, name: &str) -> Option<VmValue> {
        let removed = self.get(name)?;
        let remaining: Vec<(RuntimeString, VmValue)> =
            self.iter().filter(|(k, _)| k.as_ref() != name).collect();
        let (shape, values) = ObjData::pairs_layout(remaining);
        let count = self.slot_count();
        self.set_shape(shape);
        for at in 0..count {
            self.write_slot(at, values.get(at).copied().unwrap_or_else(VmValue::null));
        }
        Some(removed)
    }

    #[inline]
    pub fn contains_key(&self, name: &str) -> bool {
        let shape = self.shape();
        let ordered = shape.ordered_names();
        if ordered.len() <= 4 {
            return ordered.iter().any(|p| p.as_ref() == name);
        }
        shape.property_names.contains_key(name)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.shape().property_names.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn keys(&self) -> std::vec::IntoIter<RuntimeString> {
        self.shape().ordered_names().to_vec().into_iter()
    }

    pub fn iter(&self) -> std::vec::IntoIter<(RuntimeString, VmValue)> {
        self.shape()
            .fields()
            .map(|(name, slot)| {
                (
                    Arc::clone(name),
                    self.field_at(slot).unwrap_or(VmValue::null()),
                )
            })
            .collect::<Vec<_>>()
            .into_iter()
    }

    pub fn is_instance(&self) -> bool {
        self.shape().class.is_some()
    }

    pub fn class(&self) -> Option<Rc<ClassObj>> {
        self.shape().class.clone()
    }

    pub fn class_name(&self) -> String {
        match &self.shape().class {
            Some(c) => c.name.clone(),
            None => vn_core::RuntimeKind::Object.name().to_owned(),
        }
    }

    pub fn set_class(&self, class: Rc<ClassObj>) {
        self.set_shape(self.shape().with_class(class));
    }

    #[inline]
    pub fn get_field(&self, key: &str) -> Option<VmValue> {
        self.get(key)
    }

    #[inline]
    pub fn set_field(&self, key: RuntimeString, value: VmValue) {
        self.insert(key, value);
    }

    #[inline]
    pub fn set_field_str(&self, key: &str, value: VmValue) {
        if let Some(slot) = self.slot_of(key) {
            self.write_slot(slot, value);
            return;
        }
        let shape = self.shape().transition_str(key);
        let slot = shape.property_names[key];
        self.open_slot(shape, slot, value);
    }
}
