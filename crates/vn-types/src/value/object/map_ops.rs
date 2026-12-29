use super::*;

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

    #[inline]
    pub fn set(&self, name: &str, value: VmValue) -> bool {
        self.slot_of(name)
            .is_some_and(|slot| self.set_field_at(slot, value))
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

    #[inline]
    pub fn get_field(&self, key: &str) -> Option<VmValue> {
        self.get(key)
    }
}
